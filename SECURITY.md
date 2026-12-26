# Security policy

Highdive sees the screen and controls the mouse, keyboard and files of the person who runs it, so security reports matter.

## Report a vulnerability

Do not open a public issue. Use GitHub's private reporting: on the repository page, open the **Security** tab and choose [**Report a vulnerability**](https://github.com/marwanvx/highdive/security/advisories/new). Say what an attacker needs, what happens, and how to reproduce it, with the version or commit and your system. Leave out real keys and other people's data.

Fixes go into the next release. Only the [latest release](https://github.com/marwanvx/highdive/releases/latest) is supported.

## In scope

- An effect that runs although [the policy](docs/SAFETY.md) says it asks, hands back or is refused, or that runs after Stop.
- Text on a screen, web page or file that gets an approval, widens what is allowed, or reaches tools that Highdive does not offer.
- Data sent, stored or logged that [the privacy guide](docs/PRIVACY.md) says is not, including gaps in what screenshots hide.
- API keys or other secrets reaching a file, log, clipboard or the wrong server.
- Another user or computer reaching the daemon, its socket or pipe, or the GNOME extension.
- A script leaving its sandbox, or a download accepted without its pinned checksum.
- Problems in the build and release files that could change what users run.

## Out of scope

- Limits already listed under [known gaps](docs/SAFETY.md#known-gaps). Ideas to close them are welcome as ordinary issues.
- A model that does something wrong but allowed by the policy.
- Attacks that need software already running as the same user, or an administrator, on the computer.
- Vulnerabilities in a provider's service; report those to the provider.
