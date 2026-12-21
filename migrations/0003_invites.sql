CREATE TABLE invites (
    code       text PRIMARY KEY,
    server_id  uuid NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    creator_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- Null if the invite never expires.
    expires_at timestamptz,
    -- Null if the invite can be used any number of times.
    max_uses   integer CHECK (max_uses > 0),
    uses       integer NOT NULL DEFAULT 0 CHECK (uses >= 0 AND (max_uses IS NULL OR uses <= max_uses)),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX invites_server_id_idx ON invites (server_id);
