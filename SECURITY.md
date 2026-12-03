# Security

## Reporting a vulnerability

Please report a vulnerability **privately**, through GitHub's private vulnerability reporting on this repository:
open the **Security** tab and choose **Report a vulnerability**. Do not open a public issue, pull request or
discussion about it.

Say what is affected, how to reproduce it, and what an attacker could do with it. You will get an answer in that
private advisory, and we will agree on the fix and the disclosure there.

## What foundya does not protect

The deployment guide: [docs/security.md](docs/security.md).


foundya has no authentication of its own. Whoever can reach its port can search with your engine keys. The network in front
of it must decide who gets through: a NetworkPolicy, mTLS, or your own gateway that authenticates callers.

An answer to an unauthenticated request is not a vulnerability. A way around one of the guards foundya does have is. Those
guards are the `Host` and `Origin` checks of `/mcp`, the refusal of literal secrets in the configuration, and the loop guard.

foundya copies request headers such as `x-edge-sub` or `x-account-id` onto telemetry, and decides nothing from them. Anyone
who reaches the port can set them. Treat their values in your traces and logs as claims, unless your gateway removes a
client's copy before it adds its own.

## Supported versions

Fixes go to `main` and ship in the next release; only the latest release is supported.
