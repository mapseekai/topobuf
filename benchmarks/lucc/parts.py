"""Exact uncompressed TopoBuf wire-byte partition; compressed parts are not additive."""
from pathlib import Path
from collections import Counter
import json, struct
ROOT=Path(__file__).resolve().parents[2]; OUT=ROOT/'out/benchmark-lucc'
def varint(b,p=0):
    value=0; shift=0
    while True:
        byte=b[p];p+=1;value|=(byte&127)<<shift
        if byte<128:return value,p
        shift+=7
        if shift>=70:raise ValueError('invalid varint')
def fields(data):
    p=0
    while p<len(data):
        start=p;tag,p=varint(data,p);field=tag>>3;wire=tag&7
        if wire==2:
            n,p=varint(data,p);v=data[p:p+n];p+=n
        elif wire==0:
            value,p=varint(data,p);v=value
        elif wire in (1,5):
            n=8 if wire==1 else 4;v=data[p:p+n];p+=n
        else:raise ValueError('wire type')
        assert p<=len(data)
        yield field,wire,v,p-start

def packed(b):
    p=0
    while p<len(b):v,p=varint(b,p);yield v
categories=Counter(); counts=Counter(); refs=Counter(); arc_sizes=[]
def scan(data,kind):
    for field,wire,value,total in fields(data):
        child=None; category=None
        if kind=='chunk':child={3:'strings',4:'arcs',5:'layer'}.get(field)
        elif kind=='strings' and field==1:category='dictionary_utf8'
        elif kind=='arcs':
            category={1:'arc_offsets',3:'coordinates'}.get(field)
            if field==1:
                offsets=list(packed(value));arc_sizes.extend((b-a)//2 for a,b in zip(offsets,offsets[1:]));counts['arcs']+=len(offsets)-1
            if field==3:counts['stored_arc_vertices']+=len(value)//16
        elif kind=='layer':
            child={4:'ids',20:'properties',10:'point',11:'point',12:'line',13:'multiline',14:'polygon',15:'multipolygon'}.get(field)
            if field==24:category='geometry_validity'
        elif kind=='properties':
            if field in (3,4):category='property_bitmaps'
            elif 10<=field<=18:category='property_values'
        elif kind=='ids' and field in (2,3,4,5):category='feature_ids'
        elif kind in ('point','line','multiline','polygon','multipolygon'):
            if kind=='point':category={1:'geometry_offsets',3:'point_coordinates'}.get(field)
            else:
                ref_field={'line':2,'multiline':3,'polygon':3,'multipolygon':4}[kind]
                category='arc_references' if field==ref_field else 'geometry_offsets'
                if field==ref_field:refs.update(v>>1 for v in packed(value))
        if child:categories['protobuf_structure']+=total-len(value);scan(value,child)
        elif category and wire==2:
            categories[category]+=len(value);categories['protobuf_structure']+=total-len(value)
        else:categories['protobuf_structure']+=total

b=memoryview((OUT/'topobuf-none.topobuf').read_bytes())
metadata_length=struct.unpack_from('<I',b,8)[0]
index_offset,index_length=struct.unpack_from('<QQ',b,len(b)-20)
assert struct.unpack_from('<B',b,5)[0]==2
assert dict((f,v) for f,w,v,t in fields(b[16:16+metadata_length]) if w==0)[2]==2
categories.update(file_header=16,dataset_metadata=metadata_length,chunk_index=index_length,file_footer=24)
p=16+metadata_length; chunk_rows=[]
while p<index_offset:
    assert bytes(b[p:p+4])==b'TCHK' and b[p+4]==0
    raw,stored=struct.unpack_from('<QQ',b,p+8);assert raw==stored
    categories['chunk_frame_headers']+=32;refs.clear();arc_sizes.clear()
    scan(b[p+32:p+32+stored],'chunk')
    counts['arc_references']+=sum(refs.values())
    counts['shared_arcs']+=sum(v>1 for v in refs.values())
    counts['extra_reuses']+=sum(v-1 for v in refs.values())
    chunk_rows.append({'position':len(chunk_rows),'frame_bytes':stored+32,'arcs':len(arc_sizes),'references':sum(refs.values()),'shared_arcs':sum(v>1 for v in refs.values())})
    p+=32+stored
assert p==index_offset and sum(categories.values())==len(b),(sum(categories.values()),len(b))
counts['chunks']=len(chunk_rows)
result={'file_bytes':len(b),'categories':dict(categories),'topology':dict(counts),'chunks':chunk_rows,'definition':'Exact serialized bytes before chunk compression. Nested field tags and message lengths are charged to protobuf_structure.'}
(OUT/'topobuf-parts.json').write_text(json.dumps(result,indent=2))
print(json.dumps(result,indent=2))
