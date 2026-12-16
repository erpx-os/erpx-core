-- Pricing policy is prepared/reviewed with the Company's POS accounting setup.
-- Defaults preserve every existing bill and disable new charges until reviewed.
ALTER TABLE pos_settings ADD COLUMN service_policy_json TEXT NOT NULL DEFAULT
'{"version":1,"enabled":false,"rateBps":1800,"minimumGuests":6,"base":"net_items_excluding_tax","rounding":"half_up","dineInOnly":true,"taxBps":0,"taxInclusive":false,"revenueAccountId":null,"substitutionsEnabled":false,"substitutionPriceMinor":200,"demoDefault":true,"provenance":"Demo application and tax rules — confirm with the restaurant. Published menu states 18% mandatory gratuity for parties of 6+ and $2 substitutions; substitution eligibility is configured per choice."}'
CHECK (octet_length(service_policy_json) <= 32768 AND jsonb_typeof(service_policy_json::jsonb) = 'object');

-- The approved policy is frozen when the actual native bill is created.
-- Menu rows stay separate so discounts, split quantities and kitchen work never
-- treat a mandatory charge as a cashier-editable menu product.
CREATE TABLE pos_sale_charges (
    sale_id TEXT PRIMARY KEY REFERENCES pos_sales(id) ON DELETE CASCADE,
    company_id TEXT NOT NULL,
    policy_json TEXT NOT NULL CHECK (octet_length(policy_json) <= 32768 AND jsonb_typeof(policy_json::jsonb) = 'object'),
    policy_settings_version BIGINT NOT NULL CHECK (policy_settings_version > 0),
    approved_by TEXT NOT NULL CHECK (length(approved_by) > 0),
    label TEXT NOT NULL,
    guest_count INTEGER NOT NULL CHECK (guest_count BETWEEN 0 AND 100),
    base_minor BIGINT NOT NULL DEFAULT 0 CHECK (base_minor BETWEEN 0 AND 9007199254740991),
    subtotal_minor BIGINT NOT NULL DEFAULT 0 CHECK (subtotal_minor BETWEEN 0 AND 9007199254740991),
    tax_minor BIGINT NOT NULL DEFAULT 0 CHECK (tax_minor BETWEEN 0 AND 9007199254740991),
    total_minor BIGINT NOT NULL DEFAULT 0 CHECK (total_minor BETWEEN 0 AND 9007199254740991),
    revenue_account_id TEXT,
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL,
    CHECK (subtotal_minor + tax_minor = total_minor)
);
CREATE INDEX pos_sale_charges_company_idx ON pos_sale_charges(company_id, sale_id);

CREATE FUNCTION pos_sale_charge_immutable_policy() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND (
        NEW.sale_id IS DISTINCT FROM OLD.sale_id OR
        NEW.company_id IS DISTINCT FROM OLD.company_id OR
        NEW.policy_json IS DISTINCT FROM OLD.policy_json OR
        NEW.policy_settings_version IS DISTINCT FROM OLD.policy_settings_version OR
        NEW.approved_by IS DISTINCT FROM OLD.approved_by OR
        NEW.revenue_account_id IS DISTINCT FROM OLD.revenue_account_id OR
        NEW.label IS DISTINCT FROM OLD.label OR
        NEW.created_at IS DISTINCT FROM OLD.created_at
    ) THEN
        RAISE EXCEPTION 'POS_SALE_CHARGE_POLICY_IMMUTABLE';
    END IF;
    IF EXISTS (SELECT 1 FROM pos_sales s WHERE s.id = OLD.sale_id AND s.state = 'completed') THEN
        RAISE EXCEPTION 'POS_COMPLETED_SALE_CHARGE_IMMUTABLE';
    END IF;
    IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER pos_sale_charge_immutable_policy BEFORE UPDATE OR DELETE ON pos_sale_charges
FOR EACH ROW EXECUTE FUNCTION pos_sale_charge_immutable_policy();

-- Refund reservations retain their actual fee cents/account independently of
-- later policy edits or a rejected earlier refund. Menu quantities remain in
-- pos_refunds.lines_json, so this money component never creates a stock return.
CREATE TABLE pos_refund_charges (
    refund_id TEXT PRIMARY KEY REFERENCES pos_refunds(id) ON DELETE CASCADE,
    sale_id TEXT NOT NULL REFERENCES pos_sales(id),
    company_id TEXT NOT NULL,
    subtotal_minor BIGINT NOT NULL CHECK (subtotal_minor BETWEEN 0 AND 9007199254740991),
    tax_minor BIGINT NOT NULL CHECK (tax_minor BETWEEN 0 AND 9007199254740991),
    revenue_account_id TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    CHECK (subtotal_minor + tax_minor BETWEEN 1 AND 9007199254740991)
);
CREATE FUNCTION pos_refund_charge_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'POS_REFUND_CHARGE_IMMUTABLE';
END;
$$;
CREATE TRIGGER pos_refund_charge_immutable BEFORE UPDATE OR DELETE ON pos_refund_charges
FOR EACH ROW EXECUTE FUNCTION pos_refund_charge_immutable();

CREATE FUNCTION pos_charge_company_scope() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS(SELECT 1 FROM pos_sales WHERE id=NEW.sale_id AND company_id=NEW.company_id) THEN
        RAISE EXCEPTION 'POS_CHARGE_COMPANY_SCOPE' USING ERRCODE='23514';
    END IF;
    IF TG_TABLE_NAME='pos_refund_charges' THEN
        IF NOT EXISTS(SELECT 1 FROM pos_refunds r WHERE r.id=NEW.refund_id AND r.sale_id=NEW.sale_id AND r.company_id=NEW.company_id AND r.kind='sale') THEN
            RAISE EXCEPTION 'POS_REFUND_CHARGE_SCOPE' USING ERRCODE='23514';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER pos_sale_charge_company_scope BEFORE INSERT ON pos_sale_charges FOR EACH ROW EXECUTE FUNCTION pos_charge_company_scope();
CREATE TRIGGER pos_refund_charge_company_scope BEFORE INSERT ON pos_refund_charges FOR EACH ROW EXECUTE FUNCTION pos_charge_company_scope();
