const field = document.getElementById("note");
const save = document.getElementById("save");
const statusLine = document.getElementById("status");
const store = chrome.storage.local;

store.get({ note: "" }).then(({ note }) => {
  field.value = note;
  field.disabled = false;
  field.focus();
}).catch(() => {
  statusLine.textContent = "Could not read the note.";
});

field.addEventListener("input", () => {
  statusLine.textContent = "Unsaved changes";
  save.disabled = false;
});

save.addEventListener("click", async () => {
  const note = field.value;
  save.disabled = true;
  try {
    if (note) await store.set({ note });
    else await store.remove("note");
    if (field.value === note) statusLine.textContent = note ? "Saved" : "Cleared";
  } catch {
    statusLine.textContent = "Could not save the note.";
    save.disabled = false;
  }
});
