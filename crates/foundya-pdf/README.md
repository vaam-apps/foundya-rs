# foundya-pdf

Takes the text out of a PDF, page by page, for the `web_fetch` tool. A PDF comes from a stranger, so a child process of
its own reads it, under limits that the system enforces.

* `ChildReader::new(program, args)` is the `PdfReader` adapter. It starts `program` with `args`, the page to begin at and
  the most characters. It writes the PDF to the child's standard input and reads JSON from its standard output.
* `run_child(from_page, max_chars)` is what that program calls, before it starts any thread. `foundya read-pdf` does.
* The child gets no environment variable, so it knows no secret. Its limits are 192 MiB of memory, 10 s of processor time and no
  core file. The parent ends it after 15 s. One child runs at a time; other PDFs wait.
* A child that dies, runs out of a limit or answers nonsense is `PdfError::TooHard`. The service goes on.
* The text is cut between pages, and `next_page` says where it goes on. Each page begins with a line `[Page N]`.
* What holds no text is left out while the file is read: the structure tree and the bytes of pictures. A page drawn by more
  than 2 MiB is not read, and its place says so.
* No text recognition: a scan has no text, and the answer says so. A PDF with a password is `PdfError::Locked`.

The parser is [`lopdf`](https://crates.io/crates/lopdf). The child is no full sandbox: it keeps the user, the files and the
network of the service's container.

Tests: `cargo test -p foundya-pdf`. They start real child processes, and use no network.
