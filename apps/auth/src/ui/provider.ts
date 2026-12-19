for (const form of document.querySelectorAll<HTMLFormElement>("form[data-provider]")) {
  const button = form.querySelector<HTMLButtonElement>('button[type="submit"]');
  if (!button) continue;
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    button.disabled = true;
    const body = new URLSearchParams();
    for (const [name, value] of new FormData(form)) {
      if (typeof value === "string") body.append(name, value);
    }
    try {
      const response = await fetch(form.action, {
        method: "POST",
        headers: { Accept: "application/json" },
        body,
        credentials: "same-origin",
      });
      if (!response.ok) throw new Error("Provider request failed");
      const result: unknown = await response.json();
      if (
        !result ||
        typeof result !== "object" ||
        !("url" in result) ||
        typeof result.url !== "string"
      )
        throw new Error("Provider response missing redirect");
      location.assign(result.url);
    } catch {
      const query = new URLSearchParams(body.get("oauth_query") ?? "");
      query.set("failed", "1");
      location.assign(`/sign-in?${query}`);
    }
  });
  button.disabled = false;
}
