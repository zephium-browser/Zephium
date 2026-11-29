/**
 * This build has no GitHub sign-in of its own: native said so once, and it stays so
 * for the life of the app, so no surface offers the button again.
 */
let unavailable = $state(false);

export const deviceSignInUnavailable = () => unavailable;
export const markDeviceSignInUnavailable = () => (unavailable = true);
