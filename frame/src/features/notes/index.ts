import { withStyleRetry } from "$shared/ui/LazyView";

export const loadNotes = withStyleRetry(() => import("./components/Notes.svelte"));
export const loadNotesPage = withStyleRetry(() => import("./components/NotesPage.svelte"));
export const loadNoteHost = () => import("./components/NoteHost.svelte");
/** The notes Markdown parser, for a view that renders Markdown it did not write. */
export const loadMarkdown = () => import("./lib/markdown/parse");
