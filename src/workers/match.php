<?php
$data=json_decode(getenv("SG_PATTERN"), true, flags: JSON_THROW_ON_ERROR);
$delimiter=null;
foreach (["~","%","!","@","#",";","/"] as $d) {
    if (!str_contains($data["pattern"],$d)) { $delimiter=$d; break; }
}
if (!$delimiter) exit(2);
$rx=$delimiter.$data["pattern"].$delimiter.$data["flags"];
$n=preg_match_all($rx,$data["sample"],$rows,PREG_SET_ORDER|PREG_OFFSET_CAPTURE|PREG_UNMATCHED_AS_NULL);
if ($n===false) exit(2);
$result=["unit"=>"UTF-8 bytes","matches"=>[]];
foreach (array_slice($rows,0,9) as $row) {
    $groups=[];
    foreach ($row as $key=>[$s,$pos]) {
        if (is_int($key) && $key<12) $groups[]=($pos<0 ? null : [$pos,$pos+strlen($s)]);
    }
    $result["matches"][]=$groups;
}
if ($data["replacement"]!==null && $n<=8) $result["replacement"]=preg_replace($rx,$data["replacement"],$data["sample"]);
echo json_encode($result,JSON_THROW_ON_ERROR);
