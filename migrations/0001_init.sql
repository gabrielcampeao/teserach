CREATE TABLE events (
    id uuid PRIMARY KEY,
    name text NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    starts_at timestamptz NOT NULL,
    price_cents integer NOT NULL CHECK (price_cents >= 0),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE seats (
    id uuid PRIMARY KEY,
    event_id uuid NOT NULL REFERENCES events (id),
    label text NOT NULL CHECK (length(label) BETWEEN 1 AND 16),
    state text NOT NULL DEFAULT 'available' CHECK (state IN ('available', 'held', 'sold')),
    version integer NOT NULL DEFAULT 0,
    UNIQUE (event_id, label)
);

CREATE INDEX seats_event_idx ON seats (event_id);

CREATE TABLE holds (
    id uuid PRIMARY KEY,
    event_id uuid NOT NULL REFERENCES events (id),
    status text NOT NULL CHECK (status IN ('active', 'confirmed', 'expired')),
    expires_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX holds_active_expiry_idx ON holds (expires_at) WHERE status = 'active';

CREATE TABLE hold_seats (
    hold_id uuid NOT NULL REFERENCES holds (id),
    seat_id uuid NOT NULL REFERENCES seats (id),
    active boolean NOT NULL DEFAULT true,
    PRIMARY KEY (hold_id, seat_id)
);

CREATE UNIQUE INDEX hold_seats_one_active_hold_per_seat ON hold_seats (seat_id) WHERE active;

CREATE TABLE orders (
    id uuid PRIMARY KEY,
    hold_id uuid NOT NULL UNIQUE REFERENCES holds (id),
    event_id uuid NOT NULL REFERENCES events (id),
    total_cents bigint NOT NULL CHECK (total_cents >= 0),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE idempotency_keys (
    scope text NOT NULL,
    key text NOT NULL CHECK (length(key) BETWEEN 8 AND 200),
    request_hash bytea NOT NULL,
    response_status integer,
    response_body jsonb,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (scope, key)
);

CREATE INDEX idempotency_keys_created_idx ON idempotency_keys (created_at);

CREATE TABLE outbox (
    id uuid PRIMARY KEY,
    topic text NOT NULL,
    payload jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    published_at timestamptz
);

CREATE INDEX outbox_unpublished_idx ON outbox (created_at) WHERE published_at IS NULL;

CREATE TABLE processed_messages (
    message_id text PRIMARY KEY,
    processed_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE tickets (
    id uuid PRIMARY KEY,
    order_id uuid NOT NULL REFERENCES orders (id),
    seat_id uuid NOT NULL UNIQUE REFERENCES seats (id),
    code text NOT NULL UNIQUE,
    issued_at timestamptz NOT NULL DEFAULT now()
);
