ALTER TABLE manufacturing_inventory_moves
  DROP CONSTRAINT IF EXISTS manufacturing_inventory_moves_phase_check;
ALTER TABLE manufacturing_inventory_moves
  ADD CONSTRAINT manufacturing_inventory_moves_phase_check
  CHECK (phase IN ('issue', 'output', 'return'));
ALTER TABLE manufacturing_order_postings
  DROP CONSTRAINT IF EXISTS manufacturing_order_postings_phase_check;
ALTER TABLE manufacturing_order_postings
  ADD CONSTRAINT manufacturing_order_postings_phase_check
  CHECK (phase IN ('issue', 'report', 'output', 'scrap', 'cancel'));
