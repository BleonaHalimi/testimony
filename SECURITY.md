# Security

## Reporting a vulnerability

Please don't open a public issue. Report it privately instead: on the repository's **Security** tab, choose **Report a vulnerability**, or go to https://github.com/BleonaHalimi/testimony/security/advisories/new.

Say what's affected, how to reproduce it, and what an attacker could do with it. You'll get a reply within a week. A fix is released as a new patch version, and the advisory is published once it's out.

## Supported versions

Only the latest release gets security fixes.

## What counts

Testimony runs inside the apps that use it and publishes what it records, so these are vulnerabilities:

- The recorder changing what an app does, recording outside `APP_ENV=testing` or `local`, or reading more of a body than `MAX_BODY`.
- A secret the docs say is hidden reaching a recording or the page.
- A recorded value running as script on the page, or as a command when a code sample is pasted.
- `cargo testimony` writing or deleting files outside its output folder.

A secret in a field with an ordinary name reaching the page isn't one: hiding goes by name, as the [README](README.md) says. Neither is a page that someone publishes without reading it.
