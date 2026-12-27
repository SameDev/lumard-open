ALTER TABLE intent_samples ADD COLUMN predicted_tier TEXT;
ALTER TABLE intent_samples ADD COLUMN predicted_tier_confidence REAL;
ALTER TABLE intent_samples ADD COLUMN predicted_sensitivity TEXT;
ALTER TABLE intent_samples ADD COLUMN public_probability REAL;
