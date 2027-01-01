# Security Policy

## Reporting a vulnerability

Please report vulnerabilities privately via GitHub's
["Report a vulnerability"](../../security/advisories/new) form on this
repository. Do not open a public issue for security problems.

You can expect an acknowledgement within a week.

## Scope notes

- Katlendar keeps its data in files on your machine and has no server that
  sees it. What is stored where, and every address it connects to, is under
  [Data and privacy](README.md#data-and-privacy) in the README.
- Passwords, sign-ins, API keys and the links of Proton Calendar feeds are
  kept in the system's keyring, or in `secrets.json` if you allow that file.
- The links of other subscribed calendars are stored in `data.json` in plain
  text. Where a provider puts an access key in the link, anyone who can read
  that file can read that calendar. Reports that improve this are welcome.
