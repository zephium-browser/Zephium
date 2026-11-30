import postcss from "postcss";

/*
 * Product surfaces draw controls from shared/ui. A feature that styles its own
 * <button> plate, or names a size a token already names, forks the system one
 * file at a time; this check stops that at the gate.
 */

/** The surfaces the system program owns; every new one joins this list. */
export const CONTROLLED = [
  "home",
  "newtab",
  "work",
  "inbox",
  "tasks",
  "areas",
  "capture",
  "agents",
  "automations",
];

/** What makes a button a plate rather than a layout box. */
const PLATE = new Set([
  "background",
  "background-color",
  "border-radius",
  "box-shadow",
  "height",
  "block-size",
  "min-height",
  "min-block-size",
  "padding",
  "padding-inline",
  "padding-block",
]);

/** Sizes the type scale names: use the token, not the number. */
const TYPE_TOKENS: Readonly<Record<string, string>> = {
  "11px": "--text-caption",
  "12px": "--text-label",
  "13px": "--text-body",
  "15px": "--text-reading or --text-card-title",
  "22px": "--text-title",
};

export type Finding = { line: number; rule: "button-plate" | "type-token"; detail: string };

/**
 * Justified cases, by file and selector. A canvas object that is itself a
 * button, a designed toolbar or a content tile is not a control.
 */
export const JUSTIFIED: ReadonlyArray<{ file: string; selector: string; why: string }> = [
  {
    file: "home/components/DeskTools.svelte",
    selector: ".tool",
    why: "the desk island's tools: a roving toolbar with a delayed key hint no primitive draws yet",
  },
  {
    file: "newtab/components/NewTab.svelte",
    selector: ".figure",
    why: "a new tab figure is a content tile that opens its tool, not a control",
  },
];

const stripGlobal = (selector: string) =>
  selector.replace(/:global\(([^()]*(?:\([^()]*\))?)\)/gu, "$1");

/** Classes put on a raw <button> in the markup. */
function buttonClasses(markup: string): Set<string> {
  const classes = new Set<string>();
  for (const tag of markup.matchAll(/<button\b((?:[^>"'{]|"[^"]*"|'[^']*'|\{[^}]*\})*)>/gu)) {
    const attributes = tag[1] ?? "";
    for (const value of attributes.matchAll(/\bclass=(?:"([^"]*)"|\{([^}]*)\})/gu)) {
      const words =
        value[1] ??
        [...(value[2] ?? "").matchAll(/["'`]([^"'`]*)["'`]/gu)].map((one) => one[1]).join(" ");
      for (const word of words.split(/\s+/u)) if (word) classes.add(word);
    }
    for (const directive of attributes.matchAll(/\bclass:([\w-]+)/gu)) classes.add(directive[1]!);
  }
  return classes;
}

/** Whether a selector's subject is a raw button: by element, or by a class only raw buttons carry. */
function targetsButton(selector: string, classes: Set<string>): boolean {
  const subject = stripGlobal(selector)
    .split(/\s*[\s>+~]\s*/u)
    .at(-1)!;
  if (/^button(?![\w-])/u.test(subject)) return true;
  return [...subject.matchAll(/\.([\w-]+)/gu)].some((match) => classes.has(match[1]!));
}

export function scanControls(file: string, source: string): Finding[] {
  const style = /<style[^>]*>([\s\S]*?)<\/style>/u.exec(source);
  if (!style) return [];
  const offset = source.slice(0, style.index).split("\n").length - 1;
  const markup = source.slice(0, style.index) + source.slice(style.index + style[0].length);
  const classes = buttonClasses(markup);
  const justified = JUSTIFIED.filter((one) => one.file === file).map((one) => one.selector);
  const findings: Finding[] = [];
  postcss.parse(style[1]!).walkRules((rule) => {
    if (rule.parent?.type === "atrule" && /keyframes/u.test((rule.parent as postcss.AtRule).name))
      return;
    const plate = rule.nodes.find(
      (node): node is postcss.Declaration => node.type === "decl" && PLATE.has(node.prop),
    );
    const selectors = rule.selectors.filter(
      (selector) => !justified.some((one) => stripGlobal(selector).includes(one)),
    );
    if (plate && selectors.some((selector) => targetsButton(selector, classes)))
      findings.push({
        line: offset + (rule.source?.start?.line ?? 1),
        rule: "button-plate",
        detail: `${rule.selector} styles a raw <button>: use Button, IconButton, Chip or ListRow`,
      });
    rule.walkDecls("font-size", (declaration) => {
      const token = TYPE_TOKENS[declaration.value.trim()];
      if (token)
        findings.push({
          line: offset + (declaration.source?.start?.line ?? 1),
          rule: "type-token",
          detail: `font-size: ${declaration.value} is var(${token})`,
        });
    });
  });
  return findings;
}

/**
 * Existing debt, by file and how many findings it still carries. A file may
 * only go down: a new finding fails, and so does a count left higher than
 * the file now needs, so the list shrinks as files are rebuilt.
 */
export const DEBT: Readonly<Record<string, number>> = {
  "agents/components/StartSheet.svelte": 2,
  "areas/components/AreaEditor.svelte": 13,
  "areas/components/AreaProjects.svelte": 1,
  "areas/components/AreaSwitcher.svelte": 6,
  "newtab/components/DeskDay.svelte": 2,
  "newtab/components/DeskStack.svelte": 3,
  "newtab/components/NewTabAccount.svelte": 7,
  "tasks/components/TaskBulkBar.svelte": 2,
  "tasks/components/TaskCheck.svelte": 7,
  "tasks/components/TaskList.svelte": 5,
  "tasks/components/TasksNav.svelte": 3,
  "tasks/components/detail/TaskActivity.svelte": 3,
  "tasks/components/detail/TaskAgent.svelte": 2,
  "tasks/components/detail/TaskDetail.svelte": 9,
  "tasks/components/detail/TaskLinks.svelte": 6,
  "tasks/components/detail/TaskSubtasks.svelte": 2,
  "tasks/components/pickers/DatePicker.svelte": 10,
  "tasks/components/views/AreaTimeline.svelte": 2,
  "tasks/components/views/PlaceHeader.svelte": 9,
  "tasks/components/views/ProjectBoard.svelte": 2,
  "tasks/components/views/WeekStrip.svelte": 5,
  "work/components/AgentLine.svelte": 19,
  "work/components/AreaNode.svelte": 2,
  "work/components/CanvasNode.svelte": 2,
  "work/components/SelectionBar.svelte": 4,
  "work/components/SourcesRail.svelte": 3,
  "work/components/WorkCanvas.svelte": 1,
  "work/components/WorkSubjectInspector.svelte": 4,
  "work/components/asks/ConfirmCard.svelte": 2,
  "work/components/asks/EntryCard.svelte": 1,
  "work/components/asks/QuestionCard.svelte": 5,
  "work/components/asks/Remembered.svelte": 1,
  "work/components/bar/AgentFaces.svelte": 4,
  "work/components/bar/AttachPanel.svelte": 3,
  "work/components/bar/BarTool.svelte": 5,
  "work/components/bar/BlocksPanel.svelte": 2,
  "work/components/bar/ModelCard.svelte": 1,
  "work/components/bar/ModelPicker.svelte": 8,
  "work/components/bar/ModelRail.svelte": 3,
  "work/components/bar/NotePanel.svelte": 4,
  "work/components/bar/TasksPanel.svelte": 3,
  "work/components/bar/VoiceView.svelte": 7,
  "work/components/bar/WorkBar.svelte": 6,
  "work/components/board/Chart.svelte": 2,
  "work/components/board/Checklist.svelte": 1,
  "work/components/board/Code.svelte": 2,
  "work/components/board/Comparison.svelte": 2,
  "work/components/board/Document.svelte": 2,
  "work/components/board/EntityCard.svelte": 8,
  "work/components/board/Gallery.svelte": 2,
  "work/components/board/MakeTasks.svelte": 5,
  "work/components/board/Table.svelte": 4,
  "work/components/board/Trail.svelte": 1,
  "work/components/cards/AnswerCard.svelte": 2,
  "work/components/cards/NoteCard.svelte": 2,
  "work/components/cards/ObjectiveCard.svelte": 2,
  "work/components/cards/RequestText.svelte": 2,
  "work/components/cards/ResultCard.svelte": 2,
  "work/components/cards/SourcesCard.svelte": 4,
  "work/components/cards/TabCard.svelte": 1,
  "work/components/compare/Compare.svelte": 6,
  "work/components/composer/ContextManifest.svelte": 2,
  "work/components/composer/OpenTabsChip.svelte": 2,
  "work/components/lift/LiftRow.svelte": 3,
  "work/components/objects/File.svelte": 1,
  "work/components/objects/Folder.svelte": 1,
  "work/components/objects/Page.svelte": 1,
  "work/components/run/PartRow.svelte": 9,
  "work/components/start/WorkStart.svelte": 5,
};
