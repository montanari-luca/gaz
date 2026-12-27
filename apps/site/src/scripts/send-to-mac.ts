import { sentLink } from "../data/release";
import { pagePath } from "../data/site";

const LINK = sentLink("share");
const DATA: ShareData = { url: LINK, title: "Gaz", text: "Download Gaz on your Mac:" };

const root = document.documentElement;

async function copy(): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(LINK);
    return true;
  } catch {
    return false;
  }
}

function wire(panel: HTMLElement) {
  const main = panel.querySelector<HTMLAnchorElement>('[data-send="main"]');
  const share = panel.querySelector<HTMLButtonElement>('[data-send="share"]');
  const copyBtn = panel.querySelector<HTMLButtonElement>('[data-send="copy"]');
  const copyLabel = copyBtn?.querySelector<HTMLElement>("[data-copy-label]");

  const canShare = typeof navigator.share === "function" && (!navigator.canShare || navigator.canShare(DATA));
  const openSheet = async () => {
    try {
      await navigator.share(DATA);
    } catch {}
  };
  main?.addEventListener("click", (e) => {
    if (!canShare) return;
    e.preventDefault();
    void openSheet();
  });
  if (share && canShare) {
    share.hidden = false;
    share.addEventListener("click", () => void openSheet());
  }

  let timer = 0;
  copyBtn?.addEventListener("click", async () => {
    const ok = await copy();
    if (!copyLabel) return;
    copyLabel.textContent = ok ? "Link copied" : "Blocked here: email it";
    clearTimeout(timer);
    timer = window.setTimeout(() => (copyLabel.textContent = "Copy link"), ok ? 2400 : 5000);
  });
}

if (root.dataset.device === "phone") {
  const panels = document.querySelectorAll<HTMLElement>("[data-send-panel]");
  for (const panel of panels) wire(panel);
  const main = document.querySelector<HTMLElement>('[data-send-panel="main"]') ?? panels[0];

  for (const link of document.querySelectorAll<HTMLAnchorElement>("[data-download]")) {
    link.addEventListener("click", (e) => {
      e.preventDefault();
      if (!main) {
        location.href = `${pagePath("home")}#send`;
        return;
      }
      main.scrollIntoView({ behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth", block: "center" });
      main.removeAttribute("data-flash");
      void main.offsetWidth;
      main.setAttribute("data-flash", "");
    });
  }
}
