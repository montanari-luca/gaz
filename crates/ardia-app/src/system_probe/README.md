# Default browser in Settings

On Windows the poll tells the worker when to stop waiting. The final probe decides whether to accept the choice or honor a pending retry because the registered copy or the selected browser can change between reads (#18066). Even a failed launch refreshes the cached status.

## Reading the counts

- `default_browser_prompts_opened` counts successful Windows Default Apps launches, including reopens, and successful Linux `xdg-settings set` commands. Clicks combined into a pending request add nothing. macOS counts attempts before checking the bundle URL (#18132).
- `default_browser_prompts_accepted` counts at most one confirmed choice per worker. A failed Windows retry can still observe a choice made in the first window. A change after the worker exits updates Settings on the next probe without adding an acceptance.

A single Windows choice can follow several opens. Dividing accepted by opened therefore gives a different measure from the share of people who switched.

The Linux probe identifies the installed browser by desktop ID. Distinguishing multiple copies is tracked in #18112 and Flatpak support in #3643.

## PDFs

The app for PDFs is a separate choice from the browser, with its own Settings row, onboarding checkbox, cached status and pending request.

- macOS shows its own question for each, so a yes to the browser is followed by the one about PDFs when another app opens them.
- Linux changes the app without a question, so only the PDF row or checkbox does it, through `xdg-mime`. "Set Gaz as Default" leaves PDFs alone there.
- Windows has one Default Apps page for both. The person picks `.pdf` on it, and onboarding opens it once.
- The seven-day trial leaves PDFs alone.
