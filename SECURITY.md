# Security

Minitoring runs with administrator rights, so a mistake in it matters more than in an ordinary program.

Please report a vulnerability privately: open the **Security** tab of this repository and choose **Report a vulnerability**. Don't open a public issue for it. Only the latest release gets fixes.

What Minitoring does with its rights:

- It listens to Windows' own frame events. It doesn't load anything into games or read their memory.
- It reads one temperature register through the [PawnIO](https://pawnio.eu) driver, with PawnIO's official signed modules.
- It registers a scheduled task that starts Minitoring from `Program Files`, a folder only administrators can change.
- It makes no network connections. Only the installer does, and only to download PawnIO if you leave that box ticked. It checks the SHA-256 of the file before running it.
