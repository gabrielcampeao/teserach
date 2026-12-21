import http from "k6/http";
import { check } from "k6";
import { Counter } from "k6/metrics";
import exec from "k6/execution";

const BASE = __ENV.TESERACH_URL || "https://teserach.localhost";
const ROWS = 20;
const SEATS_PER_ROW = 40;
const JSON_HEADERS = { "content-type": "application/json" };

const served = new Counter("served_by");
const confirmed = new Counter("orders_confirmed");
const conflicts = new Counter("hold_conflicts");
const serverErrors = new Counter("server_errors");

export const options = {
  insecureSkipTLSVerify: true,
  hosts: { "teserach.localhost": "127.0.0.1" },
  scenarios: {
    contention: {
      executor: "ramping-vus",
      startVUs: 5,
      stages: [
        { duration: "30s", target: 60 },
        { duration: "2m", target: 60 },
        { duration: "20s", target: 0 },
      ],
    },
  },
  thresholds: {
    "http_req_duration{expected_response:true}": ["p(95)<300"],
    server_errors: ["count==0"],
    checks: ["rate>0.99"],
  },
};

export function setup() {
  const response = http.post(
    `${BASE}/v1/events`,
    JSON.stringify({
      name: `Load ${Date.now()}`,
      starts_at: "2027-09-01T20:00:00Z",
      price_cents: 2500,
      rows: ROWS,
      seats_per_row: SEATS_PER_ROW,
    }),
    { headers: { ...JSON_HEADERS, authorization: `Bearer ${__ENV.TESERACH_ADMIN_TOKEN}` } },
  );
  const event = response.json();
  const seats = http.get(`${BASE}/v1/events/${event.id}/seats`).json();
  return { eventId: event.id, seatIds: seats.map((s) => s.id) };
}

function track(response) {
  served.add(1, { pod: response.headers["X-Served-By"] || "unknown" });
  if (response.status >= 500) serverErrors.add(1);
}

export default function ({ eventId, seatIds }) {
  const window = seatIds.slice(0, 120);
  const pick = [];
  const size = 1 + Math.floor(Math.random() * 3);
  while (pick.length < size) {
    const id = window[Math.floor(Math.random() * window.length)];
    if (!pick.includes(id)) pick.push(id);
  }

  const hold = http.post(`${BASE}/v1/holds`, JSON.stringify({ event_id: eventId, seat_ids: pick }), {
    headers: JSON_HEADERS,
    responseCallback: http.expectedStatuses(201, 409),
  });
  track(hold);
  check(hold, { "hold is created or conflicts": (r) => r.status === 201 || r.status === 409 });
  if (hold.status === 409) {
    conflicts.add(1);
    return;
  }
  if (hold.status !== 201) return;

  const key = `k6-${exec.vu.idInTest}-${exec.vu.iterationInScenario}-${Date.now()}`;
  const body = JSON.stringify({ hold_id: hold.json("id") });
  const params = { headers: { ...JSON_HEADERS, "Idempotency-Key": key } };
  const order = http.post(`${BASE}/v1/orders`, body, params);
  const retry = http.post(`${BASE}/v1/orders`, body, params);
  track(order);
  track(retry);
  check(order, { "order is confirmed": (r) => r.status === 201 });
  check(retry, {
    "retry replays the same order": (r) => r.status === 201 && r.json("id") === order.json("id"),
  });
  if (order.status === 201) confirmed.add(1);
}

export function teardown({ eventId }) {
  const seats = http.get(`${BASE}/v1/events/${eventId}/seats`).json();
  const sold = seats.filter((s) => s.state === "sold").length;
  console.log(`event ${eventId}: ${sold} seats sold`);
}
