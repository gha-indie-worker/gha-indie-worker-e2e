// Scalar host helper only. No frame ownership, allocation or dispatch authority.
// Unsigned BigInt avoids Number precision loss for masks through 64 bits.
export function prefix_mask(count) {
  if (!Number.isInteger(count) || count < 0 || count > 64) throw new RangeError('capture count');
  return (1n << BigInt(count)) - 1n;
}

export function valid_mask(capacity, mask) {
  if (!Number.isInteger(capacity) || capacity < 0 || capacity > 64 ||
      typeof mask !== 'bigint' || mask < 0n || mask > 0xffffffffffffffffn) return false;
  return (mask & ~prefix_mask(capacity)) === 0n && (mask & (mask + 1n)) === 0n;
}

export function next_init(capacity, mask) {
  if (!valid_mask(capacity, mask)) return -1;
  const count = mask.toString(2).length - (mask === 0n ? 1 : 0);
  return count < capacity ? count : -1;
}

export function next_drop(capacity, mask) {
  if (!valid_mask(capacity, mask) || mask === 0n) return -1;
  return mask.toString(2).length - 1;
}

export function complete(capacity, mask) {
  return valid_mask(capacity, mask) && mask === prefix_mask(capacity);
}
