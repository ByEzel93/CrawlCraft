# Security policy

## Reporting a vulnerability

Please report a vulnerability privately, through this repository's
[security advisories](https://github.com/ByEzel93/CrawlCraft/security/advisories/new)
("Report a vulnerability"), and not in a public issue, pull request or discussion.

Say what is affected, how to reproduce it, and what an attacker could do with it. We will answer
within a week, agree a date for the fix and its disclosure with you, and credit you if you want.

## What CrawlCraft defends against

- **Pages, headers, robots.txt files and sitemaps are hostile input.** The crawler only reads them;
  nothing in a crawled page runs, except in the optional JavaScript rendering, which runs in an
  installed Chrome or Chromium with its own sandbox.
- **Passwords** for HTTP authentication are held in memory only and never written to profiles,
  settings or logs.
- **Updates:** an update is downloaded only from this repository's own release, checked against
  the release's `SHA256SUMS.txt` and, on macOS, against the app's bundle id and version, before
  it replaces the installed copy.

## Supported versions

Only the newest release gets security fixes.
