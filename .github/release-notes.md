## Install

Download one of the two Phantom files under **Assets** below; the "Source code" files aren't the app.

**Mac** (Apple silicon, macOS 13 or newer): `Phantom-@VERSION@-mac-arm64.zip`

1. Unzip it and drag **Phantom** to **Applications**.
2. Open Phantom. macOS blocks it, because it isn't notarized by Apple. Click **Done**.
3. Open **System Settings → Privacy & Security**, scroll to **Security** and click **Open Anyway**. The button is there for about an hour after step 2.
4. Enter your login password.

**Linux** (x86_64, Ubuntu 20.04, Debian 11 or newer): `Phantom-@VERSION@-linux-x86_64.tar.gz`

```sh
tar -xzf Phantom-@VERSION@-linux-x86_64.tar.gz
cd Phantom-@VERSION@-linux-x86_64
./phantom-gui
```

That first run adds Phantom to the app menu. Closing the terminal closes this window, so quit (Ctrl+Q) and
start Phantom from the menu from then on.

Updating, removing and the libraries Linux needs: [Install](https://github.com/HugeLetters/phantom/blob/v@VERSION@/README.md#install).

`SHA256SUMS` holds the checksum of each file.

Phantom is free software under the GNU General Public License, version 3. The source of this version is the
[repository at tag v@VERSION@](https://github.com/HugeLetters/phantom/tree/v@VERSION@). Each package carries the
license and the third-party notices.

Phantom's Persona themes are fan work: Phantom isn't made, approved or supported by Atlus or Sega, and *Persona* is their trademark. All drawings are Phantom's own.
