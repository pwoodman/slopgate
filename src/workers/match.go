package main

import (
    "encoding/json"
    "os"
    "regexp"
)

func main(){
    flags, pattern, sample := os.Getenv("SG_FLAGS"),os.Getenv("SG_RX"),os.Getenv("SG_SAMPLE")
    if flags!=""{pattern="(?"+flags+")"+pattern}
    rx:=regexp.MustCompile(pattern)
    rows:=[][]any{}
    for _,m:=range rx.FindAllStringSubmatchIndex(sample,9){
        groups:=[]any{}
        for i:=0;i<len(m)&&i<24;i+=2{
            if m[i]<0{groups=append(groups,nil)}else{groups=append(groups,[]int{m[i],m[i+1]})}
        }
        rows=append(rows,groups)
    }
    result:=map[string]any{"unit":"UTF-8 bytes","matches":rows}
    if r,ok:=os.LookupEnv("SG_REPLACE");ok&&len(rows)<=8 { result["replacement"]=rx.ReplaceAllString(sample,r) }
    json.NewEncoder(os.Stdout).Encode(result)
}
