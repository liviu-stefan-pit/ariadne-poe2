# Publishing Ariadne to the Microsoft Store: step by step

Ariadne goes to the Store as an **MSIX** file (the Store's app package). The Store signs it, so users get no "unknown
publisher" warning, and it updates by itself. The app and the package are ready; the steps marked **You** need the
owner's Microsoft account or a decision and can't be automated.

## Before you start: one risk to decide on

Store policy 11.2 says everything in an app must be your own, licensed, or otherwise allowed. The package contains no
files from Grinding Gear Games (GGG), but Ariadne shows GGG's tree art after its first download, and so will the
screenshots. GGG's public tree export has no licence. **You:** the safe route is to email GGG and ask for permission
first, and to keep their answer for the reviewers. Without it, the Store may reject or later remove the app.

## Part 1: set up once

### 1. Developer account (You)

1. Open <https://storedeveloper.microsoft.com> and sign in with a personal Microsoft account.
2. Choose **Individual**. It can't be changed to Company later. Microsoft's docs say registration is free.
3. Do the identity check: a government ID and a selfie, on your phone.

### 2. Reserve the name (You)

1. In Partner Center: **Apps and games > New product > MSIX or PWA app**.
2. Try `Ariadne`. If it is taken, use something like `Ariadne - Tree Planner`.
3. If you used another name, change both `DisplayName` values in `installer/msix/AppxManifest.xml` to match exactly.

### 3. Copy the identity values

1. In Partner Center, open the app, then **Product identity**.
2. Put the three values into `installer/msix/identity.json`, exactly as shown (capital letters matter):

   | Partner Center | `identity.json` |
   |---|---|
   | Package/Identity/Name | `name` |
   | Package/Identity/Publisher (starts with `CN=`) | `publisher` |
   | Package/Properties/PublisherDisplayName | `publisherDisplayName` |

### 4. Put the privacy policy online (You)

The listing needs a public link to it, and this repository is private, so a link into it does not work. The text is ready
in [privacy.md](privacy.md). Easiest: paste it into a **public** gist at <https://gist.github.com>. Its contact line points
to this repository's issues, which others can't open while it is private: replace it with a contact you want to be public.

## Part 2: build and test the package

1. Raise `version` in `Cargo.toml` (not needed the first time).
2. Build:

   ```powershell
   powershell -File tools/build-msix.ps1
   ```

   Result: `dist/Ariadne-<version>-x64.msix`, and the listing icon `dist/store-icon-300.png`. A warning about placeholders
   means Part 1, step 3 is not done.

   The Store does not accept versions that start with 0, so the package gets the app version with the first number raised
   by one: app 0.1.0 is package 1.1.0.0.
3. Install it for a test. This needs **Developer Mode** (Windows Settings, search "Developer Mode"). It lets this PC run
   unsigned apps, so switch it off again afterwards.

   ```powershell
   Add-AppxPackage -Register target\msix\AppxManifest.xml
   ```

   Start Ariadne from the Start menu. Check that it downloads the tree, that a build is still there after a restart, and
   that Settings > Copy Claude Code command gives a command with `ariadne.exe` in it.
4. While it is still installed, run Microsoft's certification check from a PowerShell window opened **as administrator**
   (about a minute, the app opens and closes by itself):

   ```powershell
   & "C:\Program Files (x86)\Windows Kits\10\App Certification Kit\appcert.exe" test -packagefullname (Get-AppxPackage *Ariadne*).PackageFullName -reportoutputpath "$env:TEMP\ariadne-cert.xml"
   ```

   `OVERALL_RESULT` in the report must be `PASS`. The optional test "Blocked executables" fails, because Ariadne can start
   other programs (its own download window, the web browser). That does not change the overall result.
5. Remove the test copy, then switch Developer Mode off:

   ```powershell
   Get-AppxPackage *Ariadne* | Remove-AppxPackage
   ```

Last done on 26 December 2026 with package 1.1.0.0: first-launch download, restart, `ariadne.exe`, the crash test and the
certification check all passed.

**Good to know:** on a PC that never had Ariadne, the Store version keeps builds and tree data in Windows' private storage
for the app. Uninstalling it deletes them, so export a build first to keep it.

## Part 3: fill in the submission (You)

In Partner Center, open the app and choose **Start submission**.

| Section | What to enter |
|---|---|
| Pricing and availability | All markets, Free |
| Category | Utilities & tools |
| Privacy policy | Yes, with the link from Part 1, step 4 |
| Age ratings | Answer the questionnaire honestly. The app has no chat, purchases, user content or gambling |
| Packages | Upload the `.msix` |
| Screenshots | At least 1, better 4. PNG, 1366 x 768 or larger. No extra logos or marketing text on them |
| Store logo | `dist/store-icon-300.png` |

**Description.** Keep the first paragraph first: the Store wants a dependency like this download named at the start.

> On first launch Ariadne downloads the passive tree data from Grinding Gear Games' public GitHub page (about 8 MB,
> internet needed once). After that it works offline.
>
> Ariadne is a free, fast passive tree planner for Path of Exile 2. Plan your build on the full tree, see the total stats
> change as you hover, search by name or stat, hide what you don't need, compare two builds and see what to refund, and
> put your points in levelling order. Import and export Path of Building codes and .build files.
>
> No ads, no accounts, no tracking.
>
> This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

**Screenshot ideas:** the whole tree with a build; a node tooltip with the stat change; Compare with red and green nodes;
Levelling order with the numbers on the tree.

**Restricted capability `runFullTrust`.** If asked why the app needs it:

> Ariadne is a classic Win32 desktop app written in Rust. It needs full trust to run as a normal desktop process, open and
> save build files the user picks, and let local tools connect over a named pipe.

**Notes for certification:**

> No account or test data is needed. The first launch needs internet to download the tree data from GitHub. The optional
> "agent control" in Settings accepts connections only from programs on the same computer. The app has no AI of its own.

Then **Submit for certification**. It takes up to three business days.

## Part 4: every update

1. Raise `version` in `Cargo.toml`. The Store refuses a version it already has.
2. Do Part 2 again.
3. In Partner Center choose **Update**, replace the package, write what is new, and submit.

Pushing a `v*` tag also builds the package on GitHub: open the Release run under **Actions** and download
`microsoft-store-msix`.

## If something goes wrong

| Problem | Fix |
|---|---|
| Upload says the identity or publisher does not match | Copy the values in Part 1, step 3 again, then rebuild |
| Upload says the name is not reserved | `DisplayName` in the manifest must be exactly the reserved name |
| `Add-AppxPackage` asks for a developer licence | Developer Mode is off |
| `build-msix.ps1` says the Windows SDK is missing | Run the `winget` command it prints |
| Rejected for content (policy 11.2) | Send GGG's permission in the certification notes |

Sources: [package requirements](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/app-package-requirements),
[creating a submission](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/create-app-submission),
[developer account](https://learn.microsoft.com/en-us/windows/apps/publish/partner-center/open-a-developer-account),
[Store policies](https://learn.microsoft.com/en-us/windows/uwp/publish/store-policies). Checked on 26 December 2026; button
names in Partner Center may differ slightly.
