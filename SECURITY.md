# Security policy

Please don't put the details of a security problem in a public issue or pull request. Open an [issue](https://github.com/Anny26022/teji/issues) that says only that you found one, and you'll get a private place to send it. Then include:

- the version, from `teji --version`, and your operating system
- the steps to reproduce the problem
- what an attacker could do with it

Remove access tokens, client IDs and account details from the report. If you exposed a token by accident, revoke it on Dhan Web: `teji auth logout` only removes it from your computer.

teji is not made by Dhan or Zerodha. Please don't send reports about teji to them.

## Not a security problem

- **teji places an order when orders are on and it is given `--confirm`.** The switch and the flag guard against mistakes, not against a program that can already run `teji` as you.
- **Your access token is in teji's config file.** On Linux and macOS only your user can read the file. Anyone who can read your files can use the token until it ends.
