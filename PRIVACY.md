# Privacy policy

*Last updated: 26 November 2026.*

This policy covers the Submarine app (Windows, macOS, Linux, Android and iOS) and the website [submarine.sinaxhpm.com](https://submarine.sinaxhpm.com).

**In short**

- Your servers, passwords, SSH keys and notes stay on your device, encrypted with a key made from your profile password. The app has no analytics, no advertising, no tracking and no crash reporting.
- There is no account, no cloud sync, no AI assistant and no feedback form. The app sends nothing to us: besides your own servers, it only asks GitHub whether a newer version exists.

## Who is responsible

Submarine is made by Sina Xhpm ([sinaxhpm.com](https://sinaxhpm.com)). The source code of the app is public at [github.com/SinaXhpm/Submarine](https://github.com/SinaXhpm/Submarine) (MIT license), so what this policy says about the app can be checked in the code.

## What stays on your device

- **Your profiles** (servers, logins, SSH keys, tunnels, notes, commands, known host keys, and passwords you choose to save from a login prompt) are stored in the app's data folder. They are encrypted with AES-256-GCM, using a key made from your profile password with Argon2id. The profile password is never stored and never sent anywhere. There is no way to recover it: if you forget it, the profile cannot be opened.
- **Quick unlock** (optional, off by default): if you turn on Windows Hello or an Android fingerprint, the profile's key is sealed to a key held by the system (the TPM or the Android Keystore). The system checks your fingerprint or PIN; the app never sees it. On Windows you can instead choose to open a profile automatically (also off by default): its key is then protected by Windows for your account, with no check at all, so anyone or any program using that Windows account can open it.
- **Settings** such as the window position, the last-used profile name and the colour theme, and choices made for this device only (a remote desktop's speed and quality, whether it shares the clipboard, the folder or drive shared with an RDP server, and which servers always get a terminal with its own login) are stored in the app's own settings, not encrypted.
- **Exported profiles and a copy in a folder**: *Export* writes a profile's encrypted file where you choose, and *A copy in a folder* (on a computer) writes the same file into a folder you choose after each change. The file stays locked with the profile password. If you put it in a folder that OneDrive, Google Drive, Dropbox or a similar service carries to other devices, that service's own terms apply; someone who gets the file could try to guess a weak profile password offline, so use a long one.
- **The clipboard** is read only when you paste. What you paste goes to the server you paste it into: a terminal, or a remote desktop's tab. With *Share the clipboard* on (the default for RDP and VNC servers), text copied on the remote desktop is put on this device's clipboard. Nothing from the clipboard is ever sent to us.
- **Remote Desktop Connection (Windows)** gets a server's saved password in a short-lived .rdp file. The password in it is encrypted with Windows DPAPI for your Windows user, and the file is deleted once it has been read. If you let the RDP app remember a login itself, Windows keeps it, not Submarine.
- **The activity log** in the app lives in memory and goes away when the app closes.

## What the app connects to

- **Your own servers.** The app connects only to the hosts you add or open, using SSH, SFTP, FTP or FTPS, Telnet, VNC or RDP, through any proxy or jump host you set up. What you type and transfer goes to that server, not to us. For a remote desktop, that includes the clipboard text you paste into it, and a folder or drive of this computer if you choose to share one with the built-in RDP client. Plain FTP, plain Telnet and plain VNC are not encrypted, and the app says so.
- **GitHub**, to look for a newer version (not in the iOS app, the Mac App Store version or the Flatpak, which their stores keep up to date). When the profile list opens, and when you press "Check for updates", the app asks GitHub's public list of releases (`api.github.com`) whether a newer version exists. The request carries the app's name and version (`submarine-app/x.y.z`) and nothing else; GitHub sees your IP address, as with any web request.
- **Links** you click open in your system browser.

Nothing else leaves your device. The app contains no third-party analytics, advertising or tracking code.

## This website

The website uses no cookies, no analytics, no advertising and no third-party scripts or fonts. Like any website, Cloudflare and the hosting provider process your IP address, the page you ask for and your browser's details in order to deliver the page, and the hosting provider keeps standard server logs for a limited time.

## Deleting your data

- **Nothing to delete on our side.** The app has no account and sends us nothing, so we hold no data about you from it.
- **Delete what is on a device** by removing the app (for the Windows portable version, the folder next to the program).
- **Exported files and copies in a folder** stay where you put them; delete them there.

## Security

Your profile password never leaves your device and is never stored. The update check to GitHub uses HTTPS.

## Children

Submarine is a tool for system administrators and developers. It is not directed at children, and we do not knowingly collect data from them.

## Changes to this policy

When this policy changes, the date at the top changes too. The full history of changes is in the repository.

## Contact

Questions or requests about your data: write to [sinaxhpm@gmail.com](mailto:sinaxhpm@gmail.com). You can also open an issue at [github.com/SinaXhpm/Submarine/issues](https://github.com/SinaXhpm/Submarine/issues) (please don't post private information there).
