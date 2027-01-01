(post, receive, work) => {
  const { parse, stringify } = JSON;
  try {
    work.watch((kind, id, isTouched) => post("work", stringify({ [kind]: isTouched })), true);
  } catch (error) {}
  return (kind, json) => {
    if (kind !== "work") return receive(kind, json);
    const { ask } = parse(json);
    let holds = true;
    try {
      holds = work.ask();
    } catch (error) {}
    post("work", stringify({ ask, holds }));
  };
}
