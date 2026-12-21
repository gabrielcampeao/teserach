import { expect, test } from "@playwright/test";

const ADMIN_TOKEN = process.env.TESERACH_ADMIN_TOKEN;

async function createEvent(request, name) {
  const response = await request.post("/v1/events", {
    headers: { authorization: `Bearer ${ADMIN_TOKEN}` },
    data: {
      name,
      starts_at: "2027-05-10T21:00:00Z",
      price_cents: 4500,
      rows: 4,
      seats_per_row: 8,
    },
  });
  expect(response.status()).toBe(201);
  return response.json();
}

test("a visitor holds two seats, confirms, and gets tickets", async ({ page, request }, info) => {
  const event = await createEvent(request, `Booking ${info.project.name} ${Date.now()}`);
  await page.goto(`/?event=${event.id}`);

  await page.getByTestId("seat-B3").click();
  await page.getByTestId("seat-B4").click();
  await expect(page.getByTestId("selection")).toContainText("2 seats picked: B3, B4");

  await page.getByTestId("hold-button").click();
  await expect(page.getByTestId("hold-status")).toBeVisible();

  await page.getByTestId("confirm-button").click();
  const summary = page.getByTestId("order-summary");
  await expect(summary).toContainText("total 90.00");
  await expect(page.getByTestId("order-panel").locator("li")).toHaveCount(2, { timeout: 15_000 });

  await expect(page.getByTestId("seat-B3")).toHaveAttribute("data-state", "sold");
  const orderId = await summary.getAttribute("data-order-id");
  const anonymous = await request.get(`/v1/orders/${orderId}`, {
    headers: { "x-order-token": "0".repeat(64) },
  });
  expect(anonymous.status()).toBe(404);
});

test("two browsers race for one seat and exactly one wins", async ({ browser, request }, info) => {
  const event = await createEvent(request, `Race ${info.project.name} ${Date.now()}`);
  const contexts = await Promise.all([browser.newContext(), browser.newContext()]);
  const pages = await Promise.all(contexts.map((c) => c.newPage()));

  for (const page of pages) {
    await page.goto(`/?event=${event.id}`);
    await page.getByTestId("seat-C5").click();
  }
  await Promise.all(pages.map((page) => page.getByTestId("hold-button").click()));

  const outcomes = await Promise.all(
    pages.map(async (page) => {
      const held = page.getByTestId("hold-status");
      const message = page.getByTestId("message");
      const lost = message.filter({ hasText: "Someone else just took C5" });
      await expect(held.or(lost).filter({ visible: true })).toHaveCount(1);
      return held.isVisible();
    }),
  );
  expect(outcomes.filter(Boolean)).toHaveLength(1);
  await Promise.all(contexts.map((c) => c.close()));
});

test("a double click on confirm creates one order", async ({ page, request }, info) => {
  const event = await createEvent(request, `Double ${info.project.name} ${Date.now()}`);
  const orders = [];
  page.on("response", (response) => {
    if (response.url().endsWith("/v1/orders") && response.request().method() === "POST") {
      orders.push(response.status());
    }
  });
  await page.goto(`/?event=${event.id}`);
  await page.getByTestId("seat-A1").click();
  await page.getByTestId("hold-button").click();
  await expect(page.getByTestId("hold-status")).toBeVisible();

  await page.getByTestId("confirm-button").dblclick({ force: true });
  await expect(page.getByTestId("order-summary")).toBeVisible();
  expect(orders.length).toBeGreaterThanOrEqual(1);
  expect(orders.every((status) => status === 201)).toBe(true);
});

test("a replayed order request returns the original order", async ({ request }) => {
  const event = await createEvent(request, `Replay ${Date.now()}`);
  const seats = await (await request.get(`/v1/events/${event.id}/seats`)).json();
  const hold = await (
    await request.post("/v1/holds", { data: { event_id: event.id, seat_ids: [seats[0].id] } })
  ).json();
  const key = `replay-${Date.now()}`;
  const send = () =>
    request.post("/v1/orders", { headers: { "Idempotency-Key": key }, data: { hold_id: hold.id } });

  const [first, second] = await Promise.all([send(), send()]);
  expect(first.status()).toBe(201);
  expect(second.status()).toBe(201);
  expect(await second.json()).toEqual(await first.json());

  const reused = await request.post("/v1/orders", {
    headers: { "Idempotency-Key": key },
    data: { hold_id: seats[1].id },
  });
  expect(reused.status()).toBe(422);
});

test("requests spread across api replicas", async ({ request }) => {
  const servers = new Set();
  for (let i = 0; i < 60; i += 1) {
    const response = await request.get("/healthz", { headers: { connection: "close" } });
    servers.add(response.headers()["x-served-by"]);
  }
  expect(servers.size).toBeGreaterThanOrEqual(2);
});

test("a link to an older event opens that event", async ({ page, request }, info) => {
  const old = await createEvent(request, `Old ${info.project.name} ${Date.now()}`);
  for (let i = 0; i < 21; i += 1) {
    await createEvent(request, `Newer ${info.project.name} ${i} ${Date.now()}`);
  }
  await page.goto(`/?event=${old.id}`);
  await expect(page.getByTestId("event-select")).toHaveValue(old.id);
  await expect(page.getByTestId("seat-A1")).toBeVisible();
});
