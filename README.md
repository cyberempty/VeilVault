# VeilVault

**Encrypt files and folders with a password, and hide them inside ordinary pictures.**

VeilVault is a portable application for Windows, Linux and macOS that combines two complementary privacy techniques in a single window:

* **Encryption** turns a file or an entire folder into a single `.veilvault` file that cannot be read without the password (and, optionally, a key file).
* **Steganography** conceals a file or folder inside a normal-looking image, so that the existence of the data is not obvious to a casual observer.

The two techniques can be used independently or together: content hidden inside an image can itself be encrypted, in which case even its original name and type are protected.

On Windows the program is a single executable of roughly 5 MB; on Linux and macOS it is built from the included source the first time it is started (see *Installation*). It requires no installation, stores no settings, does not use the network, and only writes the files that you explicitly ask it to create.

**Highlights**

* Authenticated encryption with ChaCha20-Poly1305 and a memory-hard key derivation (Argon2id).
* Works with single files and with complete folders, including empty sub-folders.
* Optional key file as a second authentication factor.
* Optional error correction (Reed-Solomon) so that a partially damaged file can still be recovered.
* Two hiding methods: pixel-level (LSB) embedding spread across the whole picture, or appending to the image file.
* Original file and folder names are encrypted together with the content.
* Safe extraction: everything is verified in memory first, nothing is ever overwritten, and nothing is written outside the chosen destination.

---

## System requirements

| Requirement | Details |
|---|---|
| Operating system | **Windows** 10 or later, 64-bit. **Linux**: a 64-bit desktop with X11 or Wayland (tested on x86_64). **macOS**: a current release, Intel or Apple silicon (not tested by the author) |
| Graphics | A graphics driver that supports OpenGL 2.0 or newer (available on practically every PC with up-to-date drivers) |
| Memory | 64 MiB for the key derivation (128 MiB with the *Fortress* option), plus roughly two to three times the size of the data being processed |
| Disk space | About 6 MB for the program (Linux and macOS: a few hundred MB are needed temporarily to build it) |
| Building (Linux, macOS) | The Rust toolchain from <https://rustup.rs> and a C compiler (Linux: e.g. `build-essential`; macOS: `xcode-select --install`). No other development libraries are needed |
| File dialogs (Linux) | `xdg-desktop-portal` (present on most desktops) or `zenity`. Without either, the *Browse* buttons do nothing; paths can still be typed, pasted or dropped on the window |

The graphics requirement exists because the interface is rendered with OpenGL (Mesa or the vendor driver on Linux). Some remote-desktop sessions and virtual machines do not provide it; in that case the program shows an explanatory message when it starts.

## Installation

VeilVault is portable. There is no installer, and nothing is added to the registry or to the system folders. The download contains:

* `VeilVault.exe` - the program for Windows;
* `VeilVault.sh` - the launcher for Linux and macOS;
* `VeilVault.command` - the launcher for macOS (double-click in Finder);
* `README.md` - this document;
* `images/` - the screenshots used in this document;
* `code/` - the complete Rust source code.

Do not run the program from inside the zip file: extract it first.

### Windows

1. Right-click the downloaded zip file and choose **Extract All...**.
2. Double-click `VeilVault.exe`. You can also copy the executable to any other location, such as the Desktop or a USB drive.

**Windows SmartScreen.** The executable is not digitally signed, so on first launch Windows may display a blue *"Windows protected your PC"* window. Click **More info**, then **Run anyway**. Some antivirus products can also be cautious with unsigned programs; the full source code is included so that the program can be inspected and rebuilt.

### Linux

1. Extract the zip and install Rust from <https://rustup.rs> (and a C compiler, for example `sudo apt install build-essential`).
2. Open a terminal in the extracted folder and run `./VeilVault.sh`. If the file is not executable, run `chmod +x VeilVault.sh` first.
3. The first start compiles the program from `code/` (a few minutes) and stores it in `bin/linux-<cpu>/`. Later starts are immediate. The program is rebuilt automatically when the source changes; `./VeilVault.sh --rebuild` forces it.

The window uses Wayland when available and X11 otherwise. For the file dialogs see *System requirements*.

### macOS

1. Extract the zip and install Rust from <https://rustup.rs> and the Xcode command line tools (`xcode-select --install`).
2. macOS blocks files downloaded from the internet. Open Terminal in the extracted folder and run `xattr -dr com.apple.quarantine .` once, or right-click `VeilVault.command` and choose **Open** the first time.
3. Double-click `VeilVault.command` (or run `./VeilVault.sh`). The first start compiles the program (a few minutes) and stores it in `bin/macos-<cpu>/`. A Terminal window stays open while VeilVault runs.

The macOS version has been prepared carefully but has **not been tested on a real Mac** by the author; please report any problem.

### Uninstalling

Delete the folder. Nothing else is left on the system.

---

## Getting started

The sidebar on the left is divided into two groups.

* **Encryption** contains **Encrypt / Decrypt**.
* **Steganography** contains **Hide in Image** and **Extract from Image**.

Three typical workflows:

1. **Protect a folder.** Open *Encrypt / Decrypt*, choose the folder, type a password twice, click **Encrypt**, and choose where to save the `.veilvault` file.
2. **Hide a file in a photo.** Open *Hide in Image*, choose the file, choose a cover photo, tick *Protect with a password*, type the password twice, and click **Hide**.
3. **Recover hidden content.** Open *Extract from Image*, choose the image, enter the password if there is one, and click **Extract**.

You can also drag a file or a folder from the file manager (Explorer, Finder, ...) onto the window to fill in the main field of the current page (see *Drag and drop* below).

---

## Encrypt / Decrypt

![Encrypt / Decrypt page](images/encrypt-decrypt-page.png)

This page encrypts a file or a whole folder into a single `.veilvault` file, and decrypts such files back to their original form.

### File or folder

The first field holds the path of the item to process. It can be typed or pasted, filled in by drag and drop, or selected with the buttons next to it:

* **Browse file** opens a standard file picker. The picker lists all files and offers a filter for `.veilvault` and `.coffer` files.
* **Browse folder** opens a folder picker, to encrypt a whole folder.

To **encrypt**, select any file or folder. To **decrypt**, select a `.veilvault` file. Files with the older `.coffer` extension, created by earlier versions of the program, are also accepted.

Once an item is selected, a short information line appears under the field. For a file it shows the name, size and extension. For a `.veilvault` file it also reports which options were used (Fortress, Repair, Compressed, Key file needed), and the optional note stored inside the file is copied into the *Note* field.

### Password and confirmation

Enter the password in the first field. The second field, *Confirm password*, is required when encrypting and must match; it is ignored when decrypting. The **Show password** check box reveals the characters that have been typed.

There is no minimum length, but the program shows a warning when the password has fewer than 12 characters, because short passwords are easier to guess. A long passphrase made of several words is both stronger and easier to remember.

> **Important:** the password cannot be recovered. If it is forgotten, the content cannot be opened by anyone, including the author of this program.

### Key file (second factor)

A key file adds a second requirement: the content can only be opened with **both** the password and the exact key file. It is entirely optional.

* **Browse** selects an existing key file. Any non-empty file up to 16 MB can be used.
* **New key** asks where to save a new key file and fills it with 256 random bytes generated by the operating system's secure random generator. The new key is selected automatically.
* **Clear** removes the key from the field.

A line under the field confirms the file name and size. Keys generated by the program are exactly 256 bytes; other sizes are accepted but flagged as unusual.

Internally, when a key file is used, the secret that feeds the key derivation is the SHA-256 hash of the password followed by the contents of the key file. A flag in the file header records that a key was used, so the program can tell you when a key file is missing instead of simply reporting a wrong password.

Keep the key file in a different place from the encrypted data. Anyone who has the file and the password can open the content; anyone who loses the key file loses the content.

### Note

The optional note is a short description stored inside the file header. It is displayed when the file is selected again, which can help to recognise a backup. **The note is stored unencrypted**, so it must not contain sensitive information.

### Options

| Option | Default | What it does |
|---|---|---|
| **Repair** | On | Adds Reed-Solomon error-correction data (RS 255/223). Every block of 223 bytes is stored with 32 extra bytes, which allows up to 16 damaged bytes per block to be repaired automatically when the file is opened. This protects against bit rot, partial disk errors and small amounts of transmission damage. The cost is a file about 14% larger. |
| **Shrink** | On | Compresses the content (zlib) before encrypting it. The program first tests a sample of the data and compresses only when it is worthwhile, so already-compressed files such as JPEG images, ZIP archives or videos are not slowed down or enlarged. |
| **Fortress** | Off | Doubles the cost of the key derivation (128 MiB of memory and 6 passes instead of 64 MiB and 3 passes). Opening the file takes about twice as long, for everyone, including an attacker who tries to guess the password. Recommended for the most sensitive data. The setting is recorded in the file, so decryption needs no extra step. |
| **Ghost flag** | Off | Sets a marker bit in the file header. It is only a marker: it does **not** make the file deniable or invisible, and `.veilvault` files always begin with a recognisable header. |
| **Force decrypt** | Off | Used only when decrypting. If the integrity check fails because the file is damaged or has been altered, the program normally refuses to continue. With this option it skips the check, applies the decryption anyway and recovers as much data as possible. The result may contain errors, and the program shows a warning when it was obtained this way. A wrong password still produces unusable output. |

### Buttons

The buttons are, from the left: **Encrypt**, **Decrypt**, **Verify**, and **Clear** on the right.

**Encrypt**

1. Select a file or folder, enter and confirm the password, and set the optional key file, note and options.
2. Click **Encrypt**. A *Save* dialog proposes the original name followed by `.veilvault`.
3. A progress indicator is shown while the key is derived and the content is processed.
4. When the operation finishes, a notification reports the original and the encrypted size.

The original file is never modified or deleted. When a folder is encrypted, the encrypted file must be saved **outside** that folder; the program refuses otherwise, because the file would otherwise try to contain itself.

**Decrypt**

1. Select a `.veilvault` file, enter the password, and select the key file if one was used.
2. Click **Decrypt**. The program decrypts and verifies the whole content in memory. Nothing is written to disk yet.
3. Only when everything has been verified does the program ask where to save the result:
   * for a file, a *Save* dialog proposes the original name, which was stored inside the encrypted data;
   * for a folder, you choose the destination folder, and the folder is rebuilt there.
4. A rebuilt folder never replaces an existing one: if the name is taken, a numbered copy such as `Documents (1)` is created. For a single file, the *Save* dialog asks for confirmation before replacing a file that already exists.

If the password or key file is wrong, or the file has been modified, no output is written and the program reports *"Wrong password or key file (or the data was modified)"*.

**Verify**

* Without a password: checks that the file header is intact and shows the format version, the content size, the options used, whether a key file is needed, and the note. If the header checksum is wrong, the file is reported as corrupt. This is a quick structural check; it cannot confirm that a password is correct.
* With a password (and key file if needed): performs a complete decryption in memory and confirms that the content is intact and authentic, then reports the type, name and size of what is inside. Nothing is written to disk. This is the best way to check a backup without restoring it.

**Clear**

Empties the path, the passwords, the note and the key field. The options are kept.

### Folders

A folder is first packed into a single archive in memory, and that archive is then encrypted like any other file. Sub-folders, empty folders and file names (including accented and non-Latin characters) are preserved. A few rules apply:

* The total size of a folder is limited to 512 MiB.
* Symbolic links, junctions and special files are not followed or stored. The program tells you how many were skipped.
* File permissions and timestamps are not stored.

When a folder is restored, the program first validates the entire archive, rebuilds the folder in a hidden temporary location, and renames it to its final name only when everything has succeeded. Paths that attempt to escape the destination (for example `..\`), absolute paths and names that Windows reserves (such as `CON` or `NUL`) are rejected.

---

## Hide in Image

![Hide in Image page](images/hide-in-image-page.png)

This page hides a file or a folder inside a picture. The result is an ordinary image that can be opened, viewed and stored like any other, but that also carries the hidden content.

### File or folder to hide

The item to conceal, selected with **Browse file** or **Browse folder**, typed, or dropped on the window. Files and folders are each limited to 512 MiB, and in practice the capacity of the chosen image is the stricter limit (see *Pixel (LSB)* below).

### Cover image

The picture that will carry the content. PNG, JPEG, BMP and WebP files can be used. The original cover file is never modified; the result is written to a new file.

For best results choose a photograph with plenty of detail and a resolution comfortably larger than the amount of data to hide. Avoid using the same cover image repeatedly for different secrets, and keep the original cover private: comparing the original with the result is the easiest way to detect modifications.

### Save result as

The path of the new image. As soon as a cover image is chosen the program proposes a name based on it, such as `holiday_hidden.png`, in the same folder. The name can be changed freely, or chosen with **Browse**. The program rejects a result name equal to the cover image or to the hidden item, so the source files are never overwritten. If a different file with the same name already exists, however, the result replaces it without asking when the name is typed in this field, so check the name before clicking **Hide**.

The extension is adjusted when needed: the pixel method always produces PNG (or BMP if the name ends in `.bmp`), and the appended method keeps the same extension as the cover image.

### Method

**Pixel (LSB)**

Every pixel of an image stores its colour in three channels (red, green and blue). This method replaces the least significant bit of some of these values with bits of the hidden data. A change of one level out of 256 in a colour channel is not perceptible.

* A small header at the very beginning of the image records the size of the content and where it starts.
* The data bits are then spread with a fixed step over the **whole** picture, starting from a random position, rather than concentrated in one block. This avoids creating a visibly or statistically different area.
* Only the red, green and blue channels are used. The transparency (alpha) channel of images that have one is left untouched.
* The result is always saved in a lossless format (PNG, or BMP), because JPEG compression would destroy the hidden bits.
* Capacity is about three bits per pixel, minus a 96-bit header:

| Picture size | Approximate capacity |
|---|---|
| 1280 x 720 | 337 KiB |
| 1600 x 1067 | 625 KiB |
| 1920 x 1080 | 759 KiB |
| 4000 x 3000 (12 megapixels) | 4.3 MiB |

**Appended to file**

The image file is left byte-for-byte identical, and the hidden data is added after its end, followed by the data length and an 8-byte marker. Image viewers ignore the extra bytes, so the picture looks exactly the same and a JPEG remains a JPEG.

* There is practically no capacity limit; the result weighs about the size of the original image plus the hidden content.
* Because the file size grows noticeably and the marker is easy to find, this method is easy to detect for anyone who looks. It is best used together with a password, so that what is found is unreadable.
* An image that already carries appended content is refused, so that existing hidden data is never silently buried.

### Output image size

Available for the pixel method. A photograph saved as PNG is much heavier than the same photograph as JPEG (a 3.4 MB JPEG of 12 megapixels can become close to 20 MB as PNG). This setting shrinks the picture before embedding, which keeps the result light.

| Choice | Behaviour |
|---|---|
| **Max 1600 px (light)** | Default. Longest side limited to 1600 pixels. |
| **Max 2048 px** | Longest side limited to 2048 pixels. |
| **Max 1280 px (lighter)** | Longest side limited to 1280 pixels. |
| **Smallest possible** | The smallest picture that still holds the content with a small margin. Lightest result, but the picture can be much smaller than the original. |
| **Keep original size (heavy)** | No resizing. Largest file and maximum capacity. |

In every case the picture is **never reduced below the size needed to hold the content** and is **never enlarged**. Resizing uses a high-quality filter (Lanczos). The appended method does not alter the picture, so this setting is disabled when that method is selected.

### Protect with a password

Without protection, the hidden content is stored in clear, together with its name and type, and a CRC-32 checksum. **Anyone who finds it can read it**, and the program warns you about this each time you hide something unprotected.

With *Protect with a password* ticked, the content is encrypted with the same engine as the *Encrypt / Decrypt* page (ChaCha20-Poly1305 with Argon2id). The original name, the type (file or folder) and the content are all encrypted, so that nothing is revealed even to someone who locates the hidden data.

* **Password** and **Confirm password** must match. The minimum length is 4 characters, and a warning appears below 12.
* **Show password** reveals the typed characters.
* **Fortress (slower, stronger)** doubles the cost of the key derivation, as described above.
* **Key file** works exactly as in the encryption page: *Browse*, *New key* and *Clear*. The key file is only used when password protection is ticked.

### Buttons

**Preview** opens a window with a thumbnail of the cover image and a summary: the cover dimensions and size; the type, name and estimated packed size of the content; the method and whether a password is used. For the pixel method it also shows the output picture size after resizing and whether the content **fits** in its capacity (or if it is **too large**, in which case a bigger image should be chosen). For the appended method it shows the approximate result size. Nothing is written.

**Hide** runs the operation. The program packs and, if requested, encrypts the content, embeds it, and writes the result. A notification reports the name and size of the new image together with the size of the original, so the effect on the weight of the picture is visible immediately.

If the image is too small, the program stops with a clear message that states how much the image can hold and how much is needed.

> **Sharing tip.** Messaging apps and social networks usually recompress the pictures that they receive, which destroys hidden data (with both methods). Send the result as a *file* or *document*, never as a photo, and check that it can still be extracted.

---

## Extract from Image

![Extract from Image page](images/extract-from-image-page.png)

This page recovers a file or folder that was hidden with *Hide in Image* (or with the earlier versions of VeilVault).

### Image with hidden content

The picture to examine, selected with **Browse**, typed, or dropped on the window. The hiding method is detected automatically; there is nothing to choose.

### Destination folder

Where the recovered file or folder will be created. It proposes the Desktop of the current user and can be changed with **Browse**. The folder is created if it does not exist. Existing items are never overwritten: a numbered copy such as `Documents (1)` is created instead.

### Password and key file

Enter the password only if the content is protected. If a key file was used when hiding, select the same file in the *Key file* section (*Browse*, *New key* and *Clear* behave as described earlier; *New key* is not normally needed on this page).

If a protected image is extracted without a password, or without the key file that it requires, nothing is written and the program tells you exactly what is missing.

### Buttons

**Extract** performs the recovery:

1. The image is scanned for hidden data. The program checks, in this order, for appended content, then for pixel-embedded content, then for the formats of older versions.
2. The content is decrypted if necessary, and fully verified in memory, including its checksum or its authentication tag.
3. Only then are the file or folder written to the destination folder, under their original names.

A notification confirms what was extracted. The possible messages are:

* *No hidden file or folder found in this image* - the image carries nothing recognisable (or the hidden data was destroyed by recompression).
* *This content is protected: enter the password*.
* *This content also needs the key file used to protect it*.
* *Wrong password or key file (or the data was modified)*.

**Inspect image** examines the image **without extracting anything and without needing a password**, and reports:

* the method that was used (pixel, appended, or an older format);
* the size of the hidden data;
* whether the content is protected by a password;
* for unprotected content, the name and type (file or folder) and, for a folder, the number of files and sub-folders it contains. For protected content these details remain hidden by design.

---

## Other features

**Drag and drop.** Dropping a file or folder from the file manager onto the window fills in the main field of the current page: the item to encrypt or decrypt, the image to extract from, or, in *Hide in Image*, the item to hide first and then the cover image (when an image is dropped after the item to hide has been set).

**Progress and notifications.** Operations that take time run in the background. While one is running, the interface is temporarily disabled and a spinner with a description is displayed. Results appear as notifications in the top-right corner: green for success, orange for warnings, red for errors. They disappear after a few seconds, or immediately when clicked. Detailed messages, such as the output of *Verify* or *Inspect image*, are shown in a dialog.

**Safe file writing.** Output files are written to a temporary file first and renamed only when complete, so an interrupted operation never leaves a half-written result. Files and folders recovered by *Extract from Image* and folders rebuilt by *Decrypt* are never overwritten: a numbered copy is created instead. Result files whose name you choose (encrypted files, decrypted single files and hidden images) replace an existing file with the same name; the *Save* dialogs ask for confirmation, but the *Save result as* field on the *Hide in Image* page does not.

**Self-test.** Running `VeilVault.exe --selftest C:\report.txt` from a command prompt (or `./VeilVault.sh --selftest report.txt` on Linux and macOS) executes an automatic end-to-end check (error correction, folder encryption with password and key file, wrong-password rejection, and hiding in an image with three different configurations) and writes the result to the given file. No window is shown.

---

## Security model

| Component | Choice |
|---|---|
| Encryption | ChaCha20-Poly1305 (authenticated encryption, 256-bit key, 96-bit random nonce) |
| Key derivation | Argon2id, 64 MiB of memory, 3 passes, 4 lanes (Fortress: 128 MiB, 6 passes), with a random 32-byte salt |
| Second factor | SHA-256 of the password followed by the key file contents, used as the secret for Argon2id |
| Integrity | The whole file header is authenticated together with the content; any modification is detected |
| Error correction | Reed-Solomon RS(255,223), applied to the encrypted data |
| Randomness | Operating-system secure random generator |

What is protected: the content, and (in the current format) the original name and the type of what was encrypted. What is **not** protected: the file size (approximately), the options used, the time of creation, and the optional note, all of which are visible in the header.

Practical advice:

* Use a long, unique passphrase. The strength of the whole system rests on it.
* Treat key files like physical keys, and store them separately from the data.
* Steganography conceals the *existence* of data only against a casual look. The pixel method can be found by statistical analysis, and the appended method is trivial to find. When the content is sensitive, always combine hiding with a password.
* The program cannot protect against malware, a keylogger, or someone watching the screen while a password is typed.
* VeilVault has not been independently audited.

## Limitations

* Files and folders are processed in memory and are limited to 512 MiB each.
* Symbolic links and junctions in folders are skipped; permissions and timestamps are not preserved.
* The pixel method holds about three bits per pixel, so small pictures cannot hide large files.
* A forgotten password or a lost key file cannot be recovered.
* Hidden data does not survive recompression, resizing, cropping or format conversion of the image performed by other programs or services.
* Folders can only be encrypted or hidden when every name inside can be restored on any system. Linux and macOS allow names that Windows does not, so the program stops with a message that names the item when it finds one containing `: " < > | ? * \`, ending with a dot or a space, a reserved name such as `CON` or `NUL`, or two names in one folder that differ only by upper/lower case. Rename it and try again.

## Compatibility with earlier files

* `.coffer` files and images made by the earlier Python version of VeilVault can still be opened. New files always use the `.veilvault` extension.
* Pixel and appended images made by the original *StegoTool* are still extracted. Images from that tool that were protected with its very old built-in encryption (Fernet) are not supported by this version.

## Troubleshooting

| Problem | Solution |
|---|---|
| Windows displays *"Windows protected your PC"* | Click **More info**, then **Run anyway**. The program is not digitally signed. |
| Linux: the *Browse* buttons do nothing | Install `xdg-desktop-portal` with the backend for your desktop (for example `xdg-desktop-portal-gtk`), or `zenity`. Meanwhile, type or paste the path, or drop the file on the window |
| macOS: *"cannot be opened because it is from an unidentified developer"* | Right-click `VeilVault.command`, choose **Open**; or run `xattr -dr com.apple.quarantine .` in the folder |
| `./VeilVault.sh`: *Rust toolchain was not found* | Install Rust from <https://rustup.rs>, open a new terminal and try again |
| The program shows a message about OpenGL | Update the graphics driver. Remote-desktop sessions and some virtual machines do not provide OpenGL; run the program on the local machine instead. |
| *Wrong password or key file* | Check the keyboard layout and Caps Lock (use *Show password*). If a key file was used, select exactly the same file. If the file may be damaged, try *Force decrypt* (Encrypt / Decrypt page). |
| *The image is too small for this content* | Choose a larger cover image, set *Output image size* to *Keep original size*, switch to *Appended to file*, or hide less data. |
| *The folder is too large* | Folders are limited to 512 MiB. Split the content or compress it first. |
| *Save the encrypted file OUTSIDE the folder* | Choose a save location that is not inside the folder being encrypted. |
| *No hidden file or folder found in this image* | The image may have been recompressed or resized (for example by a messaging app). Obtain the original file, sent as a document. |
| The result image is much larger than the cover | The pixel method saves a PNG, which is heavier than a JPEG. Lower *Output image size*, or use *Appended to file*. |

---

## Building from source

The complete source code is in the `code` folder. It is written in Rust (edition 2024) and needs a recent stable Rust toolchain (tested with Rust 1.100). The Windows executable was built with the GNU toolchain, cross-compiled from Linux. On Linux and macOS, `VeilVault.sh` runs the build for you; to do it by hand:

```
cd code
cargo build --release
```

The program is then `code/target/release/veilvault`. Always run `cargo` from inside `code`, because the build settings in `code/.cargo/config.toml` are read from the current folder.

**Cross-compiling for Windows from Linux**

```
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
cd code
cargo build --release --target x86_64-pc-windows-gnu
```

The linker and static-linking options for this target are already set in `code/.cargo/config.toml`. The executable is produced in `target/x86_64-pc-windows-gnu/release/veilvault.exe`. The release profile is tuned for size (link-time optimisation, symbols stripped), while the cryptographic components are built with full speed optimisation.

**Running the automated tests**

```
cd code
cargo test --release
```

The suite contains more than 25 tests (a few that need symbolic links or Unix file names only run on Linux and macOS) covering encryption round trips, wrong passwords and key files, header authentication, error correction and forced recovery, folder packing and restoration (including hostile archives with unsafe paths and names that could not be restored on every system), both hiding methods with and without password, preservation of the transparency channel, resizing rules, and compatibility with the formats of earlier versions.

**Source layout**

Paths are relative to the `code` folder.

| File | Role |
|---|---|
| `src/vault.rs` | `.veilvault` container: key derivation, encryption, compression, error correction |
| `src/rs.rs` | Reed-Solomon encoder and decoder |
| `src/stego.rs` | Pixel and appended hiding, detection, extraction, inspection |
| `src/folder.rs` | Folder archive, validation and safe restoration |
| `src/util.rs`, `src/error.rs` | Safe names, atomic writes, random numbers, error types |
| `src/app.rs` | Graphical interface |
| `src/dialogs.rs`, `src/selftest.rs`, `src/main.rs` | Native dialogs, built-in self-test, entry point |
| `tests/engine.rs` | Integration tests |
| `build.rs`, `assets/` | Icon and version information embedded in the executable |

## Technical reference

**`.veilvault` file.** All integers are little-endian.

| Field | Size | Description |
|---|---|---|
| Magic | 6 bytes | `VVault` (files of earlier versions begin with `Coffer` and are still readable) |
| Format version | 2 bytes | Currently 3 |
| Content size | 8 bytes | Size of the original content |
| Salt | 32 bytes | Random, for Argon2id |
| Nonce | 12 bytes | Random, for ChaCha20-Poly1305 |
| Note length and note | 2 bytes + n | Optional UTF-8 text, unencrypted |
| Timestamp | 8 bytes | Creation time (seconds since 1970) |
| Flags | 1 byte | 1 Fortress, 2 Repair, 4 Ghost, 8 Compressed, 16 Key file used |
| Checksum | 8 bytes | First 8 bytes of the SHA-256 of all the preceding header bytes |
| Body | rest | Encrypted data (see below) |

The body is the ChaCha20-Poly1305 encryption of `[type][name length][name][content]`, optionally zlib-compressed first, with the header (up to and including the flags) used as associated data. When the Repair flag is set, the encrypted data is stored as a series of frames, each made of a 2-byte length followed by an RS(255,223) block.

**Folder archive.** Starts with an 8-byte signature, followed by records of folders and files (type byte, path length, UTF-8 path with `/` separators, and for files the size and data) and an end marker. Records are stored in sorted, parent-first order.

**Pixel embedding.** A 96-bit header (`VVLS`, content length and start offset) is stored in the least significant bits of the first 96 colour values. The content bits follow, most significant bit first, at a fixed step across the remaining values, beginning at the recorded random offset.

**Appended embedding.** `image bytes + content + length (8 bytes) + marker "VVTAIL\0\1"`.

**Hidden content.** `VVP1` followed by either a clear record (type, name, size, data and CRC-32) or an encrypted `.veilvault` container.

## Credits and license

The hiding techniques (spread LSB embedding with a header, end-of-file marker, a single container for files and folders, and safe folder restoration) are inspired by the open-source application **Crypton**. VeilVault is an independent implementation; it contains no Crypton code, and the file formats are not compatible.

VeilVault is released under the MIT License, as declared in the project metadata (`code/Cargo.toml`).
