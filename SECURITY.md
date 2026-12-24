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
  hold a key or password, are held in memory only and never written to profiles, saved crawls, settings
  or logs. A password is sent only to the server it was entered for.
- **API keys** are held in memory only too. A profile, a saved crawl or an assistant that names another
  server for an AI provider doesn't get the key entered; only you can send it there, by changing the
  address yourself. A key from an environment variable is sent only to the provider's own server.
- **Remember sign-ins and keys** (Settings › Storage Mode, off by default) is the one exception: it keeps
  passwords, logins, API keys and the Google sign-ins in a file of its own, encrypted with AES-256-GCM.
  The key is in the system's password store. Turning it off deletes both, and a deletion that was cut
  short is done at the next start. Request headers that hold a
  key and the ChatGPT sign-in are never kept.
- **AI prompts** send the page content they name to the provider chosen, and only once it is connected.
- **Exports:** text from a crawled site can't run as a formula in a spreadsheet.
- **Updates:** an update is downloaded only from this repository's own release. The release's
  `SHA256SUMS.txt` must be signed with a key that only the owner has and that isn't on GitHub, and the
  download must match it, so somebody who can change the releases can't pass off a file as an update.
  On macOS the app's bundle id and version are checked too. Versions up to 0.1.10 check the sums only.

## What it doesn't

- **A file you download by hand:** the app checks its updates, but nothing checks a file taken from the releases page.
  To do it yourself, check `SHA256SUMS.txt` against `SHA256SUMS.txt.sig` (Ed25519) with the key in
  `crates/ui-egui/assets/release-keys.txt`, and then your file against the sums.
- **Your own network:** a crawled page can link to an address only your computer reaches, such as
  `localhost` or a router, and the crawler asks it like any other link, so that internal sites can be
  crawled. To crawl a site you don't trust, switch off checking external links.

## Supported versions

Only the newest release gets security fixes.
