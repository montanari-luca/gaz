(root, resting) => {
  const fields = Array.from(root.querySelectorAll("input:not([type=hidden]):not([type=password]):not([type=submit]):not([type=button]), textarea, select"));
  const isOff = (o) => o.disabled || (o.parentElement.tagName === "OPTGROUP" && o.parentElement.disabled);
  const repicked = (f) => {
    const options = Array.from(f.options);
    const marked = options.filter((o) => o.defaultSelected);
    if (f.multiple || f.size > 1 || marked.length) return options.some((o) => o.selected !== (f.multiple ? o.defaultSelected : o === marked.at(-1)));
    return ![options.find((o) => !o.disabled), options.find((o) => !isOff(o))].includes(options.find((o) => o.selected));
  };
  const changed = (f) => f.type === "checkbox" || f.type === "radio" ? f.checked !== f.defaultChecked : f.tagName === "SELECT" ? repicked(f) : f.value !== f.defaultValue;
  const at = root.activeElement;
  const editing = at && at !== resting && at.isContentEditable;
  return fields.some(changed) || !!editing;
}
