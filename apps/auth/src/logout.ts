// Native form submissions also check CSP on a redirect in Chromium. The provider's
// default confirmation policy permits only self, so an approved RP callback needs
// its exact registered origin on this confirmation document's form-action.
export function logoutConfirmationPolicy(redirect: string | null, registered: readonly string[]) {
  const base = "default-src 'none'; form-action 'self'";
  let destination = "";
  if (redirect && registered.includes(redirect)) {
    const url = new URL(redirect);
    if (["https:", "http:"].includes(url.protocol) && !url.username && !url.password && !url.hash)
      destination = ` ${url.origin}`;
  }
  return `${base}${destination}; base-uri 'none'; frame-ancestors 'none'`;
}
