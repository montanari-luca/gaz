# Notes & Chat

A manifest 3 plugin that Gaz carries inside the app: notes and AI chat that open as split panes, as in Dia 1.62.

The app writes this folder to `<data>/Plugins/notes-chat` and turns it on the first time someone picks **Chat** or
**Note** in the Add menu. Until then no AI code runs. Later launches replace the folder when the app's copy differs.
A symlink there is left alone, so you can link a working copy.

## What it does

- **Notes**: a title and Markdown text that takes its look while you type, saved as you type. Read view, copy, a list of
  all notes. A mark such as `**` shows only while the caret is inside it.
- **Chat**: streams answers from the provider you pick, with your own key. The page and notes beside the chat are its
  context: each shows as a chip above the message and is read only when you send.
- **Chat writes notes**: "summarize this in a note" adds to the note beside the chat, or opens a new one. Each write has
  Undo.
- **One panel**: picking or adding from the list turns the panel to that note or chat. Deleting the open one turns it to
  the latest other one with the list still up, or to a new one. Nothing closes a panel but the person.
- Private windows have no Chat or Note, and private tabs are never read.

## Providers

Anthropic, OpenAI, Google Gemini, xAI, Mistral, DeepSeek, Cohere, Moonshot AI, Groq, Cerebras, Together AI,
Fireworks AI, OpenRouter, Ollama, LM Studio, and any OpenAI-compatible address. Perplexity is left out: its Chat
Completions API ended on 27 September 2026. Model lists come from the provider, so new models need no update.

Requests go straight from this computer to the provider. Keys are kept in the system password store (`ardia/secrets`),
one per provider, and a custom server's key is removed with its address.

## Files

| File | Holds |
| --- | --- |
| `src/providers.ts` | Each provider's address, request shape, answer events and error messages |
| `src/stream.ts` | Server-sent events, cut anywhere |
| `src/transcript.ts` | What is sent to the model, and note blocks in its answers |
| `src/session.ts` | One chat: send, stop, retry, write to a note, undo |
| `src/context.ts` | Reading the pages and notes beside a chat |
| `src/settings.ts` | Keys, chosen model, model lists |
| `src/store.ts` | Notes and chats on disk, their pages and tabs |
| `src/ask.ts` | Streaming over `ardia/net` |
| `src/chat.tsx`, `src/note.tsx`, `src/keys.tsx`, `src/parts.tsx` | What you see |

A new file in `src/` also goes in `FILES` in `crates/ardia-app/src/plugins/v3/manager_bundled.rs`.

## Choices that look like bugs

- No `temperature` or token limit is sent, except Anthropic's required `max_tokens`: newer models refuse them.
- Page text is stored with the message it was sent with, so earlier turns never change and providers can cache them.
- A note block in a stopped or cut-off answer is never written.

## Tests

`node --test extras/plugins/notes-chat/test/*.test.ts`
