# Import browser artwork

These marks identify import sources. Logos and trademarks belong to their respective owners; they do not imply endorsement. Files are bundled locally and never fetched during onboarding or import.

Additional artwork retrieved on 2026-10-28:

| Browser   | Source                                                                                                                                                                                    |
| --------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Helium    | https://helium.computer/favicon.png                                                                                                                                                       |
| Dia       | https://www.diabrowser.com/apple-touch-icon.png                                                                                                                                           |
| Comet     | AppIcon from the official installed Comet 152.0.7977.197 macOS bundle (`Contents/Resources/app.icns`), exported at 128 px; https://www.perplexity.ai/comet                                |
| Chromium  | https://raw.githubusercontent.com/chromium/chromium/main/chrome/app/theme/chromium/product_logo_128.png                                                                                   |
| Floorp    | https://floorp.app/icon.svg?51b46abeef3fc9d9                                                                                                                                              |
| LibreWolf | https://librewolf.net/icon.svg                                                                                                                                                            |
| Waterfox  | https://www.waterfox.com/favicons/favicon.svg (intrinsic dimensions converted to a viewBox)                                                                                               |
| Opera GX  | https://cdn-production-opera-website.operacdn.com/staticfiles/assets/gx/images/welcomeGx/favicon/safari-pinned-tab.190a988cfb47.svg (with the official page’s mask-icon color, `#ff0a21`) |

## DNS provider marks

The Network settings DNS picker shows each built-in DoH provider's own mark
(`dns/`, mapped by preset id in `src/shared/brand/dns.ts`). Logos and
trademarks belong to their respective owners; they identify the provider only
and do not imply endorsement. Files are bundled locally and never fetched at
runtime. Variants of one provider (security, family, ad-blocking presets) share
that provider's mark. Retrieved on 2026-12-20:

| Provider      | File(s)                                   | Source                                                                                                                                                                      |
| ------------- | ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Cloudflare    | `dns/cloudflare.svg`                      | simple-icons 16.41.0 `cloudflare` (CC0-1.0), brand colour `#F38020`; upstream https://www.cloudflare.com/logo/ · trademark policy https://www.cloudflare.com/trademark/     |
| Quad9         | `dns/quad9.svg`                           | simple-icons 16.41.0 `quad9` (CC0-1.0), `#DC205E`; upstream https://github.com/Quad9DNS/documentation/blob/185e1289a33781e23ccea6c952f14e9b8c69234e/docs/images/favicon.svg |
| Google        | `dns/google.svg`                          | https://www.gstatic.com/firebasejs/ui/2.0.0/images/auth/google.svg (Google "G", © Google; Sketch metadata removed, paths and colours unchanged)                             |
| AdGuard       | `dns/adguard.svg`                         | simple-icons 16.41.0 `adguard` (CC0-1.0), `#68BC71`; upstream https://adguard.com/en/media-materials.html                                                                   |
| NextDNS       | `dns/nextdns.svg`                         | simple-icons 16.41.0 `nextdns` (CC0-1.0), `#007BFF`                                                                                                                         |
| Mullvad       | `dns/mullvad.svg`, `dns/mullvad-dark.svg` | simple-icons 16.41.0 `mullvad` (CC0-1.0), `#294D73`, and the same mark in white for dark themes; upstream https://mullvad.net/press                                         |
| OpenDNS       | `dns/opendns.png`                         | https://www.opendns.com/favicon.ico (32 px frame exported as PNG)                                                                                                           |
| Control D     | `dns/controld.png`                        | https://controld.com/favicon-128x128.png                                                                                                                                    |
| CleanBrowsing | `dns/cleanbrowsing.svg`                   | https://cleanbrowsing.org/custom/images/cleanbrowsing-logo.svg (view box cropped to the circular mark; wordmark removed, geometry and colour unchanged)                     |

System DNS, Custom DoH and unknown providers use Zephium's own Hugeicons glyphs.
