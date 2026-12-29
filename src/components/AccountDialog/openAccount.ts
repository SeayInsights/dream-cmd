/** Sign-in lives in one place, the profile dialog. Anywhere else that needs a sign-in asks for it with this. */
export const OPEN_ACCOUNT_EVENT = "dream-command-open-account";
export const openAccount = () => window.dispatchEvent(new CustomEvent(OPEN_ACCOUNT_EVENT, { detail: "signin" }));
