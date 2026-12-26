// Runs in its own Ego page. Only emit the matching balance, never account details.
const task = await createTaskSpace(space);
const page = task.page("p1");
await page.goto("https://studio.tripo3d.com/");
function readStudio(confirm) {
    if (location.origin !== "https://studio.tripo3d.com") return null;
    const visible = el => el && el.getClientRects().length > 0;
    const number = el => {
        const raw = el.innerText.trim();
        return /^(?:\d{1,9}|\d{1,3}(?:,\d{3}){1,2})$/.test(raw) ? raw.replaceAll(",", "") : null;
    };
    const rows = [...document.querySelectorAll('[class~="i-tripo:bolt:search"] + p')]
        .filter(el => visible(el) && el.getBoundingClientRect().top >= 0 && el.getBoundingClientRect().top < 120);
    if (rows.length !== 1) return null;
    const header = rows[0].parentElement?.parentElement;
    // The account menu and notification bell appear together in the signed-in header.
    if (!visible(header?.querySelector('button[aria-haspopup="dialog"] > span.rounded-full')) ||
        !visible(header.querySelector('button > [class~="i-tripo:bell"]'))) return null;
    const value = number(rows[0]);
    if (value === null || !confirm) return value;
    // Wait for both the personal balance dialog and the header to agree, including a real zero.
    const details = [...document.querySelectorAll('[role="dialog"] [class~="i-tripo:bolt"] + span')]
        .filter(el => visible(el) && /^(我的积分|My Credits)$/i.test(el.parentElement.previousElementSibling?.innerText.trim()));
    return details.length === 1 && number(details[0]) === value ? value : null;
}
if (await page.waitForFunction(readStudio, false, {timeout: 12000}).catch(() => false)) {
    await page.click('[class~="i-tripo:bolt:search"] + p');
    await page.waitForFunction(readStudio, true, {timeout: 9000}).catch(() => {});
    const credits = await page.evaluate(readStudio, true);
    if (credits !== null) console.log("SMOOTH_STUDIO=" + credits);
}
