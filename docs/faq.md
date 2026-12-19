# Frequently asked questions

**Why does a crawl find only one URL?**
Usually one of these. The site blocks crawlers in its robots.txt: the Response Codes tab then shows the page under Blocked by Robots.txt, and Configuration › robots.txt can ignore the rules on a site of your own. The page builds its links with JavaScript: set Configuration › Spider › Rendering to JavaScript. The site redirects to another domain: start from that address.

**Why do I get 403 or 429 answers?**
The site refuses the crawler or finds it too fast. Lower the speed in Configuration › Speed, or choose another user-agent in Configuration › User-Agent. Crawl sites you have permission to crawl.

**JavaScript rendering doesn't start. What does it need?**
Chrome or Chromium on your computer. If yours isn't found, choose it in Settings › Embedded Browser.

**My site uses a private certificate. How do I crawl it?**
Settings › Trusted Certificates: add the certificate's file, or let Discover ask the site for it.

**A filter is empty although I expected results. Why?**
Some filters need Crawl Analysis, which runs when a crawl ends or from the Crawl Analysis menu. Others follow a setting that is off; the table says so when that is the case.

**Can I crawl a list of URLs?**
Yes: Mode › List, then paste the addresses, or open a text or CSV file or an XML sitemap. To use a spreadsheet, save it as CSV first.

**Can it run without the window?**
Yes. `crawlcraft-cli crawl <URL>` crawls and writes CSV files, and `crawlcraft-cli mcp` serves the crawler to an AI assistant. `--help` lists the options.

**What leaves my computer?**
Requests to the sites you crawl, a check for updates on GitHub that you can switch off in the Help menu, and what you switch on yourself, such as PageSpeed. Help › Usage Stats is counted on your computer only.

**How do I report a problem?**
Help › Debug... › Copy gives the details of your version and system. Paste them into a [new issue](https://github.com/ByEzel93/CrawlCraft/issues/new/choose) and say what you did and what happened.
