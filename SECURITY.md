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
- **Passwords** for HTTP authentication, the cookies of sites logged in to, and request headers that
  hold a key or password, are held in memory only and never written to profiles, saved crawls, settings or logs. A password is sent only to
  the server it was entered for.
- **API keys** are held in memory only too. One from an environment variable is sent only to the provider's
  own server, so a configuration that names another server doesn't get it.
- **AI prompts** send the page content they name to the provider chosen, and only once it is connected.
- **Exports:** text from a crawled site can't run as a formula in a spreadsheet.
- **Updates:** an update is downloaded only from this repository's own release, checked against
  the release's `SHA256SUMS.txt` and, on macOS, against the app's bundle id and version, before
  it replaces the installed copy.

## What it doesn't

- **A release that isn't ours:** the checksums an update is checked against come from the same GitHub release as the
  update. They show that the download is whole, not who made it: somebody who can change this repository's releases could
  change both. The releases aren't signed yet ([#190](https://github.com/ByEzel93/CrawlCraft/issues/190)).
- **Your own network:** a crawled page can link to an address only your computer reaches, such as
  `localhost` or a router, and the crawler asks it like any other link, so that internal sites can be
  crawled. To crawl a site you don't trust, switch off checking external links.

## Supported versions

Only the newest release gets security fixes.
