import * as m from "$shared/i18n/messages";
import type { SitePermissionKindView } from "$shared/ipc/bindings";
import { IS_WINDOWS } from "$shared/platform";

// The catalog is searchable before the current profile's saved decisions arrive.
const shared = {
  camera: m.pref_privacy_camera,
  microphone: m.pref_privacy_microphone,
  geolocation: m.pref_privacy_location,
  popups: m.permission_popups,
  downloads: m.permission_downloads,
  app_links: m.permission_app_links,
};

export const sitePermissionLabels = {
  ...shared,
  notifications: m.pref_privacy_notifications,
  clipboard_read: m.permission_clipboard,
  midi: m.site_permission_midi,
  sensors: m.site_permission_sensors,
  local_fonts: m.site_permission_local_fonts,
  automatic_downloads: m.permission_automatic_downloads,
} satisfies Record<SitePermissionKindView, () => string>;

export const permissionKeywords = () => [
  m.settings_site_permissions(),
  ...Object.values(IS_WINDOWS ? sitePermissionLabels : shared).map((label) => label()),
];
