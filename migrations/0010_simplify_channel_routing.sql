-- Channels no longer hold model_map, enabled_models, or channel-level weight.
-- models.routes is the single source of truth for channel-to-model mapping and weights.
UPDATE channels
SET config = config - 'enabled_models' - 'model_map' - 'weight',
    updated_at = now()
WHERE config ?| ARRAY['enabled_models', 'model_map', 'weight'];
