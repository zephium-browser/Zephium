import type { IconSvgElement } from "@hugeicons/svelte";
import {
  Alert02Icon,
  Bug01Icon,
  DashboardSquare01Icon,
  News01Icon,
  RefreshIcon,
  Shield01Icon,
  SparklesIcon,
  SystemUpdate01Icon,
} from "@hugeicons/core-free-icons";
import * as m from "$shared/i18n/messages";
import { commands } from "$shared/ipc/bindings";
import { IS_MAC } from "$shared/platform";
import type { SidebarCardAction } from "$shared/ui/SidebarCard";
import { releaseNotesUrl, updates } from "$domain/updates";
import { runtime } from "$domain/runtime";
import * as intro from "./intro.svelte";
import * as notices from "./notices.svelte";
import type { UpdateCard, UpdatePill } from "./select";

const REPORT_URL = "https://github.com/zephium-browser/Zephium/issues/new?template=bug_report.yml";

export type CardView = {
  key: string;
  title: string;
  detail?: string;
  items?: string[];
  icon: IconSvgElement;
  actions: SidebarCardAction[];
  dismiss: () => void;
  /** A passing notice leaves on its own; one that asks for action stays. */
  expires?: number;
};

export function cardView(card: UpdateCard): CardView {
  if (card.kind === "session") {
    return {
      key: "session",
      title: m.session_set_aside_title(),
      detail: m.session_set_aside_detail(),
      icon: Alert02Icon,
      actions: [],
      dismiss: notices.dismissSession,
    };
  }
  if (card.kind === "cleanup") {
    return {
      key: "cleanup",
      title: m.runtime_cleanup_title(),
      detail: m.runtime_cleanup_detail(),
      icon: Shield01Icon,
      actions: [],
      dismiss: notices.dismissCleanup,
    };
  }
  if (card.kind === "desk") {
    return {
      key: "desk",
      title: m.update_desk_title(),
      detail: card.plain ? m.update_desk_detail_plain() : m.update_desk_detail(),
      items: intro.offerFailed() ? [m.intro_failed()] : undefined,
      icon: DashboardSquare01Icon,
      actions: [
        {
          label: card.plain ? m.update_desk_try() : m.update_desk_show(),
          icon: DashboardSquare01Icon,
          onclick: () => void intro.open(card.plain),
        },
      ],
      dismiss: intro.dismiss,
    };
  }
  if (card.kind === "updated") {
    return {
      key: `updated:${card.version}`,
      title: m.update_done_title({ version: card.version }),
      items: notices.highlights(card.version),
      icon: SparklesIcon,
      actions: [
        {
          label: m.update_whats_new(),
          icon: News01Icon,
          dismisses: true,
          onclick: () =>
            void commands.browserOpenUrl(releaseNotesUrl(card.version), true).catch(() => {}),
        },
        {
          label: m.update_report_problem(),
          icon: Bug01Icon,
          onclick: () => void commands.browserOpenUrl(REPORT_URL, true).catch(() => {}),
        },
      ],
      dismiss: notices.acknowledgeUpdate,
      expires: 12_000,
    };
  }
  if (card.target === "browser_runtime") {
    return {
      key: "security:browser_runtime",
      title: m.update_webview_title(),
      detail: m.update_webview_detail(),
      icon: Shield01Icon,
      actions: [],
      dismiss: notices.dismissSecurity,
    };
  }
  return {
    key: "security:operating_system",
    title: IS_MAC ? m.update_security_mac_title() : m.update_security_system_title(),
    detail: m.update_security_detail(),
    icon: Shield01Icon,
    actions: IS_MAC
      ? [
          {
            label: m.update_security_open(),
            icon: SystemUpdate01Icon,
            onclick: () => void commands.openSoftwareUpdate().catch(() => {}),
          },
        ]
      : [],
    dismiss: notices.dismissSecurity,
  };
}

export const PILL_ICON = RefreshIcon;

export const pillLabel = (pill: UpdatePill) =>
  pill.kind === "manual"
    ? m.update_install_manual()
    : pill.kind === "ready"
      ? m.update_relaunch()
      : pill.kind === "restart"
        ? restartLabel(pill.reason)
        : m.update_installing();

/** What restarting does, said on the pill and in Settings › About. */
const restartLabel = (reason: "runtime_update" | "profile") =>
  reason === "profile" ? m.navigation_error_restart() : m.update_restart_finish();

/** A pill whose action is under way takes no second press. */
export const pillBusy = (pill: UpdatePill) =>
  pill.kind === "installing" || (pill.kind === "restart" && pill.pending);

export function activatePill(pill: UpdatePill) {
  if (pill.kind === "manual")
    void commands.browserOpenUrl(releaseNotesUrl(pill.version), true).catch(() => {});
  else if (pill.kind === "ready") void updates.relaunch();
  else if (pill.kind === "restart") void runtime.relaunch();
}
