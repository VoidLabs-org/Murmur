ALTER TABLE messages
    ADD COLUMN reply_to_id uuid,
    -- Null if the message was never edited.
    ADD COLUMN edited_at timestamptz,
    -- A deleted message keeps its row, so that replies to it still have something to refer to.
    ADD COLUMN deleted_at timestamptz,
    ADD CONSTRAINT messages_reply_to_fkey
        FOREIGN KEY (channel_id, reply_to_id) REFERENCES messages (channel_id, id),
    -- Its text must not stay.
    ADD CONSTRAINT messages_deleted_text_is_erased CHECK (deleted_at IS NULL OR content = '');

-- Without it, deleting a channel would search the whole channel for replies to each message.
CREATE INDEX messages_reply_to_idx ON messages (channel_id, reply_to_id)
    WHERE reply_to_id IS NOT NULL;
