ALTER TABLE channels
    -- Empty when the channel has no topic.
    ADD COLUMN topic text NOT NULL DEFAULT '',
    -- Also finds a server's channels, so the old index is no longer needed.
    ADD CONSTRAINT channels_server_id_name_key UNIQUE (server_id, name);

DROP INDEX channels_server_id_idx;
