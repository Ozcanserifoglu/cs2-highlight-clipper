# Signing the Windows program

Windows SmartScreen warns about programs that are not signed with a code signing certificate that Microsoft trusts. A self-signed certificate does not remove that warning, so this project does not use one.

The release workflow has a signing step that stays off until the repository has two secrets:

- `WINDOWS_CERT_PFX`: the certificate and its private key as a `.pfx` file, base64 encoded (`base64 -w0 cert.pfx` on Linux, `[Convert]::ToBase64String([IO.File]::ReadAllBytes("cert.pfx"))` in PowerShell).
- `WINDOWS_CERT_PASSWORD`: the password of that file.

With both set, the next release signs `cs2clip.exe` with signtool and a DigiCert timestamp before the checksum is taken. Without them the step prints that it skipped and the release goes out unsigned.

## Ways to get a certificate

- An OV code signing certificate from a certificate authority. It costs money every year, and SmartScreen still warns until enough people have downloaded signed copies. Since June 2023 new OV certificates are issued on hardware tokens or cloud HSMs, so check that the one you buy can be exported as a `.pfx` or used from CI before paying.
- SignPath Foundation signs open source projects for free. The repository has to be public, and SignPath reviews the project first. Signing then runs through their GitHub integration instead of the `.pfx` step above.
- Azure Trusted Signing is a Microsoft service with a monthly fee. It needs an Azure account and an identity check, and it also signs from CI through its own GitHub action instead of a `.pfx`.

The last two would need their own step in `.github/workflows/release.yml`. Nothing here creates an account or pays for anything.
