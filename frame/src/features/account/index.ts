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
