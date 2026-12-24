# Using extensions in Zephium

Extensions are available on Windows and macOS. Compatibility depends on the
extension and the platform; successful installation does not guarantee that all
of its features work.

## Install and review access

Open the extension's Chrome Web Store listing and choose **Add to Zephium**.
Zephium acquires the original package from Google. Review the requested access
and compatibility limitations before accepting installation.

Review any reported limitations: declared APIs and features may be unavailable
even when the package can be installed. Package validation and installation
do not turn those unavailable capabilities into supported ones. A recommendation
or catalog entry is not a permission grant or a permanent compatibility guarantee.

## Manage and update

Use the extension manager to enable, disable or remove an extension and change
its site access. Zephium checks Store-installed extensions for updates in the
background. Updates that need additional access wait for review. Extensions
installed from local files or folders are not updated automatically.

An entry marked **Couldn't start** reports its activation problem. Choose
**Retry** to attempt activation again. A capacity problem may require
disabling another extension; a restart requirement cannot be repaired by
repeatedly retrying in the same session. Pending activation and cleanup can keep
resources reserved, and limits differ between platforms.

## Native applications and limitations

On macOS, connecting an extension to a native application requires its
reviewed access and the application's own browser-trust setup. On Windows,
native messaging is available for publisher-verified extensions (Chrome Web
Store or signed `.crx`) that declare the `nativeMessaging` permission and whose
host manifest is registered under
`HKCU\Software\Google\Chrome\NativeMessagingHosts\<host>` (or the `HKLM`
equivalent) with the extension's origin in `allowed_origins`. Unpacked folders
and plain `.zip` sideloads cannot reach native hosts. A separately named development or QA browser has a
distinct identity; trusting it does not
necessarily trust another build. On macOS, unsigned local development builds
do not provide the same identity as a properly signed application.

On macOS, external native-app access requires authenticated package provenance
and reviewed native-messaging authority. Installing an extension or offering a
compatibility transport does not grant that authority. Use the extension's
reported limitations rather than assuming every native API is available.

Extensions do not run in private windows. On Windows, WebView2 accepts an
extension in an InPrivate profile (install, list and enable succeed) but never
executes its content scripts there, so extensions stay disabled in private
profiles. A manifest that explicitly asks to run in private windows
(`incognito: "spanning"` or `"split"`) is labelled "Can't run in Private
windows"; a manifest declaring `omnibox` is labelled "Can't add an address bar
keyword".

For an issue, include the extension version, operating system, browser version,
operation attempted and visible error. Report security issues privately through
[SECURITY.md](../SECURITY.md). Engineering ownership and qualification are in
[the extension scope](extension-release-scope.md).

## Features that stay unavailable

Some extension features depend on Chrome, Google services or browser surfaces
that Zephium does not provide. They are not stubbed: the extension receives its
normal error, or the install review reports the limitation up front.

- **Google account sign-in** (`identity.getAuthToken`, manifest `oauth2` key)
  depends on Chrome sign-in. Extensions that can use the standard
  `identity.launchWebAuthFlow` API can run their own sign-in flow instead; that
  API is present in the Windows extension runtime.
- **ChromeOS-only APIs** (`chrome.enterprise.*`, `chrome.fileSystemProvider`)
  and Chrome Web Store payments or licensing have no Windows or macOS
  equivalent here.
- **Manifest V2** packages are rejected on Windows
  (`Windows currently supports Manifest V3 extensions.`) rather than partially
  run.
- **Browser surfaces Zephium does not host** are reported during install
  review: side panel, developer tools panels, new tab/history/bookmarks page
  overrides and omnibox keywords. Extensions keep their other features.
- **Private windows** are unsupported as described above.
