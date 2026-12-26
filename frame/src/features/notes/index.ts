export const loadNotes = () => import("./components/Notes.svelte");
export const loadNotesPage = () => import("./components/NotesPage.svelte");
export const loadNoteHost = () => import("./components/NoteHost.svelte");
export const loadNotePicture = () => import("./lib/editor/read-picture");
/** The notes Markdown parser, for a view that renders Markdown it did not write. */
export const loadMarkdown = () => import("./lib/markdown/parse");
