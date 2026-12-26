# Security Policy

## Reporting a vulnerability

Please report security vulnerabilities privately using GitHub's
vulnerability reporting form:

https://github.com/webcoyote/secrets/security/advisories/new

Do not open a public issue, pull request, or discussion for a suspected
vulnerability.

Leaks of secret values are the most important class to report: any way for
a setting's value to reach command-line arguments, temporary files, logs,
terminal output it shouldn't, a file readable by other users, git history,
or a store other than the one chosen.

A useful report includes:

- the secrets version (`secrets --version`), the method (`file`,
  `environment` or `document`), and your operating system
- steps to reproduce, ideally a minimal proof of concept
- the impact: which secret is exposed, and to whom

## Supported versions

Fixes are made against the latest release. Please confirm the issue
reproduces on it before reporting.
