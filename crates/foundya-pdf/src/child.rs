//! The two sides of the child process: who starts it, and what it does.

use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use foundya_domain::{PdfError, PdfText};
use foundya_ports::PdfReader;
use rustix::process::{Resource, Rlimit, setrlimit};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::Command;
use tokio::sync::Semaphore;

/// The address space of the child, its program included.
const MEMORY_BYTES: u64 = 192 << 20;
/// The processor time of the child, in seconds.
const CPU_SECONDS: u64 = 10;
/// The time of the child on the clock.
const WALL: Duration = Duration::from_secs(15);

/// Reads each PDF in a child process, one at a time: the memory limit above is then the most that PDFs take.
pub struct ChildReader {
    program: PathBuf,
    args: Vec<String>,
    one: Semaphore,
}

impl ChildReader {
    /// `program` with `args` must call [`run_child`] and nothing else.
    #[must_use]
    pub fn new(program: PathBuf, args: Vec<String>) -> Self {
        Self {
            program,
            args,
            one: Semaphore::new(1),
        }
    }

    async fn ask(&self, pdf: &[u8], from_page: u32, max_chars: usize) -> Option<Vec<u8>> {
        let mut child = Command::new(&self.program)
            .args(&self.args)
            .args([from_page.to_string(), max_chars.to_string()])
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        let (mut stdin, stdout) = (child.stdin.take()?, child.stdout.take()?);
        let write = async move {
            // A child that ended early closed this pipe: what it said, or that it said nothing, is the answer.
            let _ = stdin.write_all(pdf).await;
        };
        let mut said = Vec::new();
        // JSON writes a character in at most six bytes (`\u0001`); a longer answer is not the child's own.
        let mut stdout = stdout.take(max_chars as u64 * 6 + 1024);
        let ((), read) = tokio::join!(write, stdout.read_to_end(&mut said));
        read.ok()?;
        child.wait().await.ok()?.success().then_some(said)
    }
}

#[async_trait]
impl PdfReader for ChildReader {
    async fn read(
        &self,
        pdf: Vec<u8>,
        from_page: u32,
        max_chars: usize,
    ) -> Result<PdfText, PdfError> {
        let _one = self.one.acquire().await.map_err(|_| PdfError::TooHard)?;
        let said = tokio::time::timeout(WALL, self.ask(&pdf, from_page, max_chars))
            .await
            .ok()
            .flatten()
            .ok_or(PdfError::TooHard)?;
        serde_json::from_slice::<Answer>(&said)
            .map_err(|_| PdfError::TooHard)?
            .into()
    }
}

/// What the child writes.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Answer {
    Text {
        text: String,
        pages: u32,
        next_page: Option<u32>,
    },
    Unreadable,
    Locked,
    NoSuchPage,
    TooHard,
}

impl From<Result<PdfText, PdfError>> for Answer {
    fn from(read: Result<PdfText, PdfError>) -> Self {
        match read {
            Ok(PdfText {
                text,
                pages,
                next_page,
            }) => Self::Text {
                text,
                pages,
                next_page,
            },
            Err(PdfError::Unreadable) => Self::Unreadable,
            Err(PdfError::Locked) => Self::Locked,
            Err(PdfError::NoSuchPage) => Self::NoSuchPage,
            Err(PdfError::TooHard) => Self::TooHard,
        }
    }
}

impl From<Answer> for Result<PdfText, PdfError> {
    fn from(answer: Answer) -> Self {
        Err(match answer {
            Answer::Text {
                text,
                pages,
                next_page,
            } => {
                return Ok(PdfText {
                    text,
                    pages,
                    next_page,
                });
            }
            Answer::Unreadable => PdfError::Unreadable,
            Answer::Locked => PdfError::Locked,
            Answer::NoSuchPage => PdfError::NoSuchPage,
            Answer::TooHard => PdfError::TooHard,
        })
    }
}

/// The whole life of the child: limit itself, read a PDF from the standard input, write an answer to the standard output.
/// Call it before any thread or runtime exists.
///
/// # Errors
/// When a limit cannot be set (nothing is read then) or a pipe breaks.
pub fn run_child(from_page: u32, max_chars: usize) -> std::io::Result<()> {
    let limit = |resource, most| {
        let most = Some(most);
        setrlimit(
            resource,
            Rlimit {
                current: most,
                maximum: most,
            },
        )
    };
    limit(Resource::As, MEMORY_BYTES)?;
    limit(Resource::Cpu, CPU_SECONDS)?;
    limit(Resource::Core, 0)?;
    let mut pdf = Vec::new();
    std::io::stdin().lock().read_to_end(&mut pdf)?;
    let answer = Answer::from(crate::read::text(&pdf, from_page, max_chars));
    let mut stdout = std::io::stdout().lock();
    serde_json::to_writer(&mut stdout, &answer)?;
    stdout.flush()
}
