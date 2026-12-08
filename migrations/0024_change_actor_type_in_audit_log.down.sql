-- Preserve API-token actors in the USERNAME domain using a valid, recognizable
-- identifier: "api" followed by the token UUID without hyphens.
ALTER TABLE audit_logs
    ALTER COLUMN actor TYPE USERNAME
    USING (
        CASE
            WHEN actor ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
                THEN 'api' || replace(lower(actor), '-', '')
            ELSE actor
        END
    )::USERNAME;
