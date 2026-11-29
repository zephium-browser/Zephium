export const loadAccountButton = () => import("./components/AccountButton.svelte");
/** The account in the profile menu: kept out of the launch graph, loaded once the menu mounts. */
export const loadAccountCard = () => import("./components/AccountCard.svelte");
/** The Account tool's body. */
export const loadAccountPanel = () => import("./components/AccountPanel.svelte");
/** Signing in with an emailed code, on the Account page or in the Account tool. */
export const loadAccountSignIn = () => import("./components/AccountSignIn.svelte");
export {
  SUPPORT_MAIL,
  codeDigits,
  explainAccountFault,
  explainChangeError,
  plausibleEmail,
} from "./lib/account";
