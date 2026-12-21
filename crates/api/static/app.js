const state = { eventId: null, seats: [], picked: new Set(), hold: null, timer: null };
const $ = (id) => document.getElementById(id);

async function api(path, options = {}) {
  const response = await fetch(path, {
    ...options,
    headers: { "content-type": "application/json", ...(options.headers || {}) },
  });
  const body = await response.json().catch(() => ({}));
  return { status: response.status, body };
}

function say(text) {
  $("message").textContent = text;
}

function labelOf(id) {
  const seat = state.seats.find((s) => s.id === id);
  return seat ? seat.label : id;
}

function renderSeats() {
  const rows = new Map();
  for (const seat of state.seats) {
    const row = seat.label[0];
    if (!rows.has(row)) rows.set(row, []);
    rows.get(row).push(seat);
  }
  const map = $("seats");
  map.replaceChildren();
  for (const [row, seats] of rows) {
    const line = document.createElement("div");
    line.className = "row";
    line.setAttribute("role", "row");
    const label = document.createElement("span");
    label.className = "row-label";
    label.textContent = row;
    line.append(label);
    for (const seat of seats) {
      const button = document.createElement("button");
      button.className = "seat";
      button.type = "button";
      button.textContent = seat.label;
      button.dataset.state = seat.state;
      button.setAttribute("data-testid", `seat-${seat.label}`);
      button.setAttribute("aria-label", `Seat ${seat.label}, ${seat.state}`);
      button.setAttribute("aria-pressed", String(state.picked.has(seat.id)));
      button.disabled = seat.state !== "available" || state.hold !== null;
      button.addEventListener("click", () => toggle(seat.id));
      line.append(button);
    }
    map.append(line);
  }
  const count = state.picked.size;
  $("selection").textContent = count === 0 ? "Pick up to 8 seats." : `${count} seat${count === 1 ? "" : "s"} picked: ${[...state.picked].map(labelOf).join(", ")}`;
  $("hold").disabled = count === 0 || state.hold !== null;
}

function toggle(id) {
  if (state.picked.has(id)) {
    state.picked.delete(id);
  } else if (state.picked.size < 8) {
    state.picked.add(id);
  } else {
    say("A hold can have at most 8 seats.");
  }
  renderSeats();
}

async function loadSeats() {
  if (!state.eventId) return;
  const { status, body } = await api(`/v1/events/${state.eventId}/seats`);
  if (status !== 200) return;
  state.seats = body;
  for (const id of [...state.picked]) {
    const seat = state.seats.find((s) => s.id === id);
    if (!seat || seat.state !== "available") state.picked.delete(id);
  }
  renderSeats();
}

function startCountdown(expiresAt) {
  clearInterval(state.timer);
  const tick = () => {
    const left = Math.max(0, Math.round((new Date(expiresAt) - Date.now()) / 1000));
    $("countdown").textContent = `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
    if (left === 0) clearInterval(state.timer);
  };
  tick();
  state.timer = setInterval(tick, 1000);
}

async function holdSeats() {
  say("");
  const { status, body } = await api("/v1/holds", {
    method: "POST",
    body: JSON.stringify({ event_id: state.eventId, seat_ids: [...state.picked] }),
  });
  if (status === 201) {
    state.hold = body;
    $("hold-panel").hidden = false;
    startCountdown(body.expires_at);
    say("Seats held. Confirm before the timer runs out.");
  } else if (status === 409) {
    const taken = (body.seats || []).map(labelOf).join(", ");
    say(`Someone else just took ${taken}. Pick another seat.`);
  } else {
    say(body.message || "The seats could not be held.");
  }
  await loadSeats();
}

function orderKey(holdId) {
  const name = `teserach-order-key-${holdId}`;
  let key = sessionStorage.getItem(name);
  if (!key) {
    key = crypto.randomUUID();
    sessionStorage.setItem(name, key);
  }
  return key;
}

async function showTickets(orderId, accessToken) {
  for (let attempt = 0; attempt < 20; attempt += 1) {
    const { status, body } = await api(`/v1/orders/${orderId}`, {
      headers: { "x-order-token": accessToken },
    });
    if (status === 200 && body.tickets.length > 0) {
      const list = document.createElement("ul");
      for (const ticket of body.tickets) {
        const item = document.createElement("li");
        item.textContent = `${labelOf(ticket.seat_id)}: ${ticket.code}`;
        list.append(item);
      }
      const title = document.createElement("p");
      title.textContent = "Tickets";
      $("order-panel").append(title, list);
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 500));
  }
}

async function confirmOrder() {
  if (!state.hold) return;
  $("confirm").disabled = true;
  const { status, body } = await api("/v1/orders", {
    method: "POST",
    headers: { "idempotency-key": orderKey(state.hold.id) },
    body: JSON.stringify({ hold_id: state.hold.id }),
  });
  if (status === 201) {
    clearInterval(state.timer);
    $("hold-panel").hidden = true;
    const panel = $("order-panel");
    panel.hidden = false;
    const summary = document.createElement("p");
    summary.dataset.orderId = body.id;
    summary.setAttribute("data-testid", "order-summary");
    summary.textContent = `Order ${body.id} confirmed, total ${(body.total_cents / 100).toFixed(2)}`;
    panel.replaceChildren(summary);
    say("");
    state.picked.clear();
    await loadSeats();
    await showTickets(body.id, body.access_token);
  } else if (status === 410) {
    say("Your hold expired. Pick the seats again.");
    resetHold();
  } else {
    say(body.message || "The order could not be confirmed.");
    $("confirm").disabled = false;
  }
}

function resetHold() {
  clearInterval(state.timer);
  state.hold = null;
  $("hold-panel").hidden = true;
  $("confirm").disabled = false;
  loadSeats();
}

function addOption(select, event) {
  const option = document.createElement("option");
  option.value = event.id;
  option.textContent = event.name;
  select.append(option);
}

async function loadEvents() {
  const { body } = await api("/v1/events");
  const events = Array.isArray(body) ? body : [];
  const select = $("event");
  select.replaceChildren();
  for (const event of events) addOption(select, event);

  const wanted = new URLSearchParams(location.search).get("event");
  if (wanted && !events.some((e) => e.id === wanted)) {
    const { status, body: event } = await api(`/v1/events/${encodeURIComponent(wanted)}`);
    if (status === 200) {
      addOption(select, event);
      events.push(event);
    } else {
      say("That event does not exist. Showing the latest event instead.");
    }
  }
  state.eventId = events.some((e) => e.id === wanted) ? wanted : events[0] ? events[0].id : null;
  select.value = state.eventId || "";
  await loadSeats();
}

$("event").addEventListener("change", (e) => {
  state.eventId = e.target.value;
  state.picked.clear();
  resetHold();
});
$("hold").addEventListener("click", holdSeats);
$("confirm").addEventListener("click", confirmOrder);
setInterval(loadSeats, 3000);
loadEvents();
