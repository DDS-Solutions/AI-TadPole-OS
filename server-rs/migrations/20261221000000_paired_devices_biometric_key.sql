-- Migration: Add separate hardware-biometric decision public key to paired_devices (RMS-03)
-- Separates background polling/session authentication (`public_key`) from hardware-biometric
-- oversight decision signing (`decision_public_key`) so non-biometric session keys cannot
-- forge HITL approvals.
ALTER TABLE paired_devices ADD COLUMN decision_public_key TEXT;
