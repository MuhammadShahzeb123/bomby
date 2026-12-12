(site, contact, values) => {
    if (!isSecureContext || location.origin !== site || window !== top) return false;
    const visible = field => !field.disabled && !field.readOnly &&
        field.getClientRects().length && getComputedStyle(field).visibility === "visible";
    if (contact) {
        const keys = ["name", "email", "tel", "address-line1", "address-level2", "postal-code"];
        let filled = false;
        for (const element of document.querySelectorAll("input[autocomplete]")) {
            if (!visible(element) || element.value || !["text", "email", "tel"].includes(element.type)) continue;
            const key = element.autocomplete.split(" ").pop();
            const value = values[keys.indexOf(key)];
            if (!value || !element.form || new URL(element.form.action, location.href).origin !== site) continue;
            element.value = value;
            element.dispatchEvent(new Event("input", { bubbles: true }));
            filled = true;
        }
        return filled;
    }
    const [username, password] = values;
    const passwords = Array.from(document.querySelectorAll('input[type="password"]')).filter(visible);
    if (passwords.length !== 1) return false;
    const field = passwords[0];
    const form = field.form;
    if (!form || new URL(form.action, location.href).origin !== site ||
        field.autocomplete === "new-password" || field.value) return false;
    const user = Array.from(form.querySelectorAll('input[autocomplete="username"],input[type="email"],input[type="text"],input:not([type])')).find(visible);
    if (user && user.value && user.value !== username) return false;
    if (user) user.value = username;
    field.value = password;
    for (const element of [user, field]) {
        if (element) element.dispatchEvent(new Event("input", { bubbles: true }));
    }
    return true;
}
