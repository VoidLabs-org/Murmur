CREATE TABLE servers (
    id         uuid PRIMARY KEY,
    owner_id   uuid NOT NULL REFERENCES users (id),
    name       text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE members (
    server_id uuid NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    user_id   uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    joined_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (server_id, user_id)
);

-- Finds a user's servers, already in the order they were created.
CREATE INDEX members_user_id_server_id_idx ON members (user_id, server_id);

CREATE TABLE channels (
    id        uuid PRIMARY KEY,
    server_id uuid NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    type      text NOT NULL CHECK (type IN ('text')),
    name      text NOT NULL
);

CREATE INDEX channels_server_id_idx ON channels (server_id);
