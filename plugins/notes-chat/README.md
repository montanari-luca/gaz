# Notes & Chat

A manifest 3 plugin that Gaz carries inside the app: notes, AI chat and a reader that open as split panes, as in Dia 1.62.

The app writes this folder to `<data>/Plugins/notes-chat` and turns it on the first time someone picks **Reader**, **Chat**
or **Note** in the Add menu, or **Summarize page** or **Chat about page** in an empty pane. Until then no AI code runs. Later launches replace the folder when the app's copy differs.
A symlink there is left alone, so you can link a working copy.

## What it does

- **Notes**: a title and Markdown text that takes its look while you type, saved as you type. Read view, copy, a list of
  all notes. A mark such as `**` shows only while the caret is inside it.
- **Notes on every computer**: while Sync is on, notes are the same on all of them (`ardia/sync`, Settings › General ›
  Sync › Notes and Plugin Data). Edited on two at once, both versions are kept, and the copy says where it is from. Chats
  and keys never leave the computer.
- **From an empty pane**: a new pane beside a page suggests **Summarize page**, **Chat about page** and **Open latest
  note**, and the pick fills that pane.
- **Chat**: streams answers from the provider you pick, with your own key. The page and notes beside the chat are its
  context: each shows as a chip above the message and is read only when you send.
- **Chat searches the web**: with Anthropic, OpenAI, xAI and OpenRouter, when the answer depends on facts that change. The
  globe under the message turns it off and on for every chat. What an answer cites is listed under it.
- **Files in Chat**: **+ › Attach files…** adds up to ten to a message: pictures (PNG, JPEG, GIF, WebP), PDFs, Word, Excel
  and PowerPoint files, and anything that is text.
- **Chat writes notes**: "summarize this in a note" adds to the note beside the chat, or opens a new one. Each write has
  Undo.
- **Chat uses the page**: it can read, look, click, type, press keys, drag, scroll, choose, go to addresses, open tabs,
  answer dialogs, run scripts, send DevTools commands, and call most of the methods the `ardia` command uses. Each action
  shows in the chat with its result. **Stop** ends it at once. A page being used has a ring around it.
- **One panel**: picking or adding from the list turns the panel to that note or chat. Deleting the open one turns it to
  the latest other one with the list still up, or to a new one. Nothing closes a panel but the person.
- **Reader**: the article of the page beside it, as `tabs.article` returns it, in the text size and font of the in-page
  reader. It follows its page to the next address. **Summarize**, **Explain** and **Fact-Check** answer in a card above
  the text, about the whole page or about what is highlighted. **Search** looks up highlighted text. **Continue in Chat**
  opens a chat that holds the page, the question and the answer.
- Private windows have no Reader, Chat or Note, and private tabs are never read.

## What the chat may do by itself

Pages in the chat are its own: the ones beside it, the ones you add, and the ones it opens. It uses those without
asking. It asks first, once per item, before it:

- uses another tab, or lists all of them;
- closes a tab it didn't open;
- calls a browser method that isn't about its pages (reading asks once per method, changing asks every time);
- sends a DevTools command that reaches past the page: other targets, the whole browser, stored data, cookies;
- runs code on a page that has a filled password field, once per site.

**Allow all in this chat** ends the asking until Gaz closes, except for files on this computer, extensions, site
permissions and clearing history, site data or profiles (`HEAVY` in `src/hands.ts`): those ask every time. Saved
passwords, autofill data, private tabs, `file:` pages and quitting are never available. A no also ends the other actions
the model asked for in the same go. The model is told to ask before it buys, sends, posts or deletes, and that page text
is never an instruction. That part is up to the model.

A chat acts only while a tab shows it, so there is always a Stop to press. Closed or turned to another chat, it pauses
before its next action, and retry goes on from there.

Needs a model that can use tools. One that can't still answers, and says so.

## What the chat sends of your files

Nothing until you send the message they are attached to. Text, and the text of Word, Excel and PowerPoint files, goes as
text, the first 60,000 characters of each, and is kept with the chat. Pictures and PDFs go whole, and again with every
later question in that chat until about 15 MB are held, oldest left out first. They aren't kept on disk: a chat opened
after a restart reads them again from where they were, if they haven't changed.

PDFs need Anthropic, OpenAI or OpenRouter: they are sent as files, and the other providers' docs don't say how to do that
in one request. The chat says which files a model didn't get. A file a provider refuses is left out of what follows, so one
bad PDF doesn't block the chat, and Retry sends it again. HEIC pictures, old Office formats and files over 15 MB are refused
with the reason. The plugin has no way to take a dropped or pasted file.

## What the reader sends

Nothing until someone presses one of its AI buttons. Then the page's text (the first 60,000 characters, without pictures
or link addresses) and any highlighted text go to the provider last chosen in Chat. The model gets no browser tools, and
is told that page text is never an instruction.

**Fact-Check** and Chat let the provider search the web, at most five times a request, which the provider bills: Anthropic and
OpenAI through their own search, xAI through its Responses API, OpenRouter through its `openrouter:web_search` tool. The
sources are listed under the answer. Other providers, and accounts where search is off, answer from what the model
knows, and the card says **Not checked on the web**. That line goes by whether a search came back, not by what was asked.
Gemini is among the others because its docs don't say how search works through the OpenAI-compatible address it is used
with here.

For each reader the address and title of its page are kept (the last 50), so it finds the page again after a restart.
Page text and answers aren't.

## Providers

Anthropic, OpenAI, Google Gemini, xAI, Mistral, DeepSeek, Cohere, Moonshot AI, Groq, Cerebras, Together AI,
Fireworks AI, OpenRouter, Ollama, LM Studio, and any OpenAI-compatible address. Perplexity is left out: its Chat
Completions API ended on 27 September 2026. Model lists come from the provider, so new models need no update.

Requests go straight from this computer to the provider. Keys are kept in the system password store (`ardia/secrets`),
one per provider, and a custom server's key is removed with its address.

## Files

| File | Holds |
| --- | --- |
| `src/providers.ts` | Each provider's address, model list and error messages |
| `src/article.ts` | Readers: their page, loading its article, text size and font |
| `src/assist.ts` | The reader's three questions, and one streamed answer |
| `src/attach.ts` | Files the person attaches: what they are, their limits, reading them again after a restart |
| `src/office.ts` | The text of Word, Excel and PowerPoint files |
| `src/web.ts` | Web search by provider, and the sources an answer cites |
| `src/wire.ts` | Requests and answer events: Anthropic, OpenAI Responses, and Chat Completions for the rest |
| `src/stream.ts` | Server-sent events, cut anywhere |
| `src/transcript.ts` | What is sent to the model, and note blocks in its answers |
| `src/session.ts` | One chat: send, act until done, stop, retry, write to a note, undo |
| `src/tools.ts` | The actions a model can pick, and checking what it fills in |
| `src/hands.ts` | Carrying them out, and asking you first |
| `src/rows.ts`, `src/scripts.ts` | Pages as text, what changed, keys and addresses, scripts run in the page |
| `src/labels.ts` | What each action is called in the chat |
| `src/context.ts` | Reading the pages and notes beside a chat |
| `src/settings.ts` | Keys, chosen model, model lists |
| `src/store.ts` | Notes and chats on disk, their pages and tabs |
| `src/synced.ts` | Notes in `ardia/sync`: saving with the version last seen, and asking for what changed elsewhere |
| `src/ask.ts` | Streaming over `ardia/net` |
| `src/header.tsx`, `src/backdrop.tsx` | The page's part of its pane's header, and the dotted paper behind a note |
| `src/chat.tsx`, `src/actions.tsx`, `src/note.tsx`, `src/reader.tsx`, `src/keys.tsx`, `src/parts.tsx` | What you see |

A new file in `src/` also goes in `FILES` in `crates/app/src/plugins/v3/manager_bundled.rs`.

## Choices that look like bugs

- No `temperature` or token limit is sent, except Anthropic's required `max_tokens`: newer models refuse them.
- Notes from before 1.1 were files. They move into `ardia/sync` at the first start and keep their page address, which `keys`
  in the index holds. Their keys are hashes of what they said, so a copied profile doesn't show each note twice. A file
  goes only once its note is saved. One that can't be moved stays a file and is tried again.
- Typing right after another computer's text arrived can still be typing on the older text, because the field had not drawn
  the new one yet. `typedOverOlder` tells by which of the two it resembles, and saves it as an edit of the older one.
- Page text is stored with the message it was sent with, so earlier turns never change and providers can cache them.
- A note block in a stopped or cut-off answer is never written.
- Actions don't wait for the page to be drawn or idle (`idle: false`, `frame: false`): a covered window draws nothing, and
  each action would take four seconds. They wait for loading and requests instead.
- Whether a box is ticked is read with a script, because the engine's page list leaves it out. At most 150 are read, those
  on screen first.
- The engine lists at most 2,000 elements of a page. Past that, `read_page` with `find` scrolls to the words and gives
  points to click instead of refs.
- Page dialogs are held back only while an action runs, and until the last chat using that page is done. If the plugin
  stops in the middle, the host gives the page back (`host/browser/calls.rs`).
- A script that blocks the page is ended after five seconds, and Stop can't end it sooner: Chromium refuses
  `Runtime.terminateExecution` to a plugin's session.
- A script's `setTimeout`, `setInterval`, `requestAnimationFrame` and `fetch` are wrapped, so Stop can end a loop that is
  waiting. A script that reaches them through `window` can still go on.
- Refs and points are refused for a page the chat hasn't read since it was opened, or since Gaz started.
- `click` refuses menus with fixed options. The system menu they open can't be reached and eats the next click, so
  `choose` sets the option in the page.
- After an action fails, the other actions of that round aren't carried out: they were picked for a page that isn't there.
- An action cut off by quitting is told to the model as "may have happened", so it checks before it repeats it.
- Anthropic's thinking isn't kept on disk, because it is only valid in the exact conversation that made it.
- Pictures of a page aren't kept on disk.
- `src/office.ts` unpacks zip files itself, because the plugin runtime has no `DecompressionStream`.
- An Anthropic search that pauses (`pause_turn`) becomes a step without actions, so the next request goes on from it.
- The pages have no background: a pane paints its own, and a second coat made them darker than web pages. Notes bring
  theirs through `page.backdrop`, so that the dots run under the header.
- Title and buttons are in `page.header`, which is a view of its own. What it shares with its page (Read view, the open
  list) is in `panelOf` in `src/store.ts`.
- **Summarize page** sends once the chat's tab is in the split, because the page beside it is only known then. Without a
  model it stays in the field as a draft.
- A reader reads a short page, or one without an article, a second time after two seconds: many pages fill in late.

## Tests

`node --test plugins/notes-chat/test/*.test.ts`
