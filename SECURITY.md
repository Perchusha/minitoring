# Security

Minitoring runs with administrator rights, so a mistake in it matters more than in an ordinary program.

Please report a vulnerability privately: open the **Security** tab of this repository and choose **Report a vulnerability**. Don't open a public issue for it. Only the latest release gets fixes.

What Minitoring does with its rights:

- It listens to Windows' own frame events. It doesn't load anything into games or read their memory.
- It reads one temperature register through the [PawnIO](https://pawnio.eu) driver, with PawnIO's official signed modules.
- It registers a scheduled task that starts Minitoring from `Program Files`, a folder only administrators can change.
- Once a day (an hour later if there was no connection), and when you press the button in the settings, it asks GitHub for the latest release. The request carries nothing about you or your computer. You can switch the daily check off in the settings. It makes no other network connections.
- An update is only started if it is signed with the project's key, whose public half is built into the program, if its version is newer, and if its SHA-256 is the signed one. It is downloaded into `Program Files`, so another program can't swap it. The private key is a secret of this repository's release workflow: the signature stops a replaced file, but not someone who has taken over the GitHub account itself.
- The installer downloads PawnIO if you leave that box ticked, and checks the SHA-256 of the file before running it. An update never does.
- The settings window, which usually has the same rights, reads the name and the icon out of the files of the programs that are open, as data: nothing of them is run. A web page or a folder is not opened by Minitoring itself but handed to Explorer.
