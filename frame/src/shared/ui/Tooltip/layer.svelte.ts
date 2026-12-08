/** The window's tooltip layer, one per app root. */
export const layer = $state({
  mounted: 0,
  /** The chrome is too narrow to hold a drawn tooltip, as the column-wide view
   *  beside a page can be: the system draws one from `title` instead. */
  native: false,
});
