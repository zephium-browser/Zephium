import type { ItemBody } from "$shared/ipc/bindings";

export function itemSize(body: ItemBody) {
  switch (body.kind) {
    case "user":
      return (
        body.text.length +
        body.attachments.reduce((size, item) => size + item.id.length + item.label.length, 0)
      );
    case "agent":
      return body.markdown.length;
    case "reasoning":
      return body.summary.length;
    case "command":
      return body.command.length + body.cwd.length + body.output_tail.length;
    case "file_change":
      return body.files.reduce(
        (size, file) =>
          size +
          file.path.length +
          file.diff.length +
          (file.kind.kind === "move" ? file.kind.from.length : 0),
        0,
      );
    case "tool":
      return body.name.length + (body.server?.length ?? 0) + body.input.length + body.result.length;
    case "search":
      return body.query.length;
    case "plan":
      return body.entries.reduce((size, entry) => size + entry.text.length, 0);
    case "subagent":
      return body.label.length + (body.parent?.length ?? 0);
    case "notice":
      return body.text.length;
  }
}
