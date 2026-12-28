"use strict";
const {pattern,sample,flags,replacement} = JSON.parse(process.env.SG_PATTERN);
const re = new RegExp(pattern, "dg"+flags);
const matches = [];
for (const m of sample.matchAll(re)) {
  matches.push(m.indices.slice(0,12));
  if (matches.length === 9) break;
}
const result = {unit:"UTF-16 code units",matches};
if (replacement!==null && matches.length<=8) result.replacement=sample.replace(re,replacement);
process.stdout.write(JSON.stringify(result));
