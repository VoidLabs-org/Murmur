CREATE TABLE messages (
    id         uuid NOT NULL,
    channel_id uuid NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    -- No cascade: the messages of someone who left stay.
    author_id  uuid NOT NULL REFERENCES users (id),
    content    text NOT NULL,
    -- Chosen by the author's client, so that sending again never saves a message twice.
    nonce      uuid NOT NULL,
    -- Also the order of the history, read backwards for the newest messages.
    PRIMARY KEY (channel_id, id),
    UNIQUE (channel_id, author_id, nonce)
);
