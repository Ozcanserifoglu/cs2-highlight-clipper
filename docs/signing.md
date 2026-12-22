# Signing the Windows program

Windows SmartScreen warns about a program until enough people have downloaded it. An unsigned program starts from zero with every release. With a certificate that Microsoft trusts, the publisher builds up a reputation that carries over to later releases, but the first signed ones can still show the warning. A self-signed certificate does not help, so this project does not use one.

The release workflow has a signing step that stays off until the repository has two secrets:

- `WINDOWS_CERT_PFX`: the certificate and its private key as a `.pfx` file, base64 encoded (`base64 -w0 cert.pfx` on Linux, `[Convert]::ToBase64String([IO.File]::ReadAllBytes("cert.pfx"))` in PowerShell).
- `WINDOWS_CERT_PASSWORD`: the password of that file.

With both set, the next release signs `cs2clip.exe` with signtool and a DigiCert timestamp before the checksum is taken. Without them the step prints that it skipped and the release goes out unsigned.

## Ways to get a certificate

- An OV code signing certificate from a certificate authority. It costs money every year: Microsoft puts it at $150 to $300. SmartScreen still warns until enough people have downloaded signed copies. The dearer EV certificates used to skip the warning, but Microsoft ended that in 2024 and now treats them like OV ones. Since June 2023 new OV certificates are issued on hardware tokens or cloud HSMs, so check that the one you buy can be exported as a `.pfx` or used from CI before paying.
- SignPath Foundation signs open source projects for free. This one does not qualify as it stands: SignPath asks for an open source licence, which the repository does not have, and allows no closed source parts, while `cs2clip.exe` carries Valve's `steam_api64.dll`. Where a project does qualify, signing runs through their GitHub integration instead of the `.pfx` step above, and the publisher Windows shows is SignPath Foundation.
- Azure Artifact Signing (called Trusted Signing before) is a Microsoft service for about $10 a month. It needs an Azure account and an identity check, and Microsoft takes individual developers only from the USA and Canada. New programs signed with it can show the warning too. It signs from CI through its own GitHub action instead of a `.pfx`.

The last two would need their own step in `.github/workflows/release.yml`. Nothing here creates an account or pays for anything.

Checked in December 2026 against Microsoft's pages on [signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options), [SmartScreen reputation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation) and [Artifact Signing](https://learn.microsoft.com/azure/artifact-signing/quickstart), and [SignPath's terms](https://signpath.org/terms).
