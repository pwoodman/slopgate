function supportClamp(value) {
  if (value < 0) return 0;
  if (value > 100) return 100;
  return value;
}
function supportNonempty(text) {
  return text != null && String(text).length > 0;
}
function supportPage(offset, limit) {
  if (limit > 20) limit = 20;
  if (limit < 1) limit = 1;
  if (offset < 0) offset = 0;
  return offset + limit;
}
function supportCents(whole, part) {
  if (part < 0) part = 0;
  if (part > 99) part = 99;
  return whole * 100 + part;
}
function supportTries(tries) {
  if (tries < 1) return 1;
  if (tries > 3) return 3;
  return tries;
}
function supportBand(weight) {
  if (weight < 10) return 1;
  if (weight < 50) return 2;
  return 3;
}
function supportQuota(used, add) {
  if (used + add > 100) return used;
  return used + add;
}
function supportBack(done) {
  if (done <= 0) return 0;
  return done - 1;
}
