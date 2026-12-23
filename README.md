# arcus-vector

[arcus-memcached](https://github.com/naver/arcus-memcached)에서 벡터 유사도 검색을 할 수 있게 해 주는 확장 모듈입니다.

arcus-vector 모듈은 arcus-memcached 구동 시에 `-X` 옵션으로 불러올 수 있습니다.
ASCII 프로토콜에 `vop` 명령을 추가해서, 벡터를 저장하고 가장 가까운 벡터를 찾을 수 있게 합니다.
명령별 사용법은 [docs/commands.md](docs/commands.md)를 참고하세요.

- **인덱스**는 인덱스 이름을 key로 갖는 Map item입니다.
- 각 **벡터**는 그 Map의 element이고, **vkey**로 구분됩니다. JSON 메타데이터를 함께 저장할 수 있습니다.
- 검색은 HNSW 그래프([usearch](https://github.com/unum-cloud/usearch))로 합니다.

## 호환 버전

arcus-vector는 arcus-memcached의 **`develop` 브랜치**와 호환됩니다.

## 빌드

빌드하려면 arcus-memcached를 빌드할 때 나오는 `config.h`, `config_static.h`와
`include/memcached/*.h` 헤더가 저장소 루트에 있어야 합니다.

```sh
cargo build --release
```

결과물은 `target/release/libarcus_vector.so`입니다(macOS에서는 `libarcus_vector.dylib`).

## 실행

평소처럼 arcus-memcached를 띄우면서 `-X` 옵션에 라이브러리 경로를 넘깁니다.

```sh
memcached ... -X <install_path>/libarcus_vector.so
```

## 사용 예시

아래 예시는 4차원 벡터를 텍스트로 보냅니다. 명령 줄에는 뒤따르는 데이터 줄의 바이트 수를 적습니다.

```
vop create docs 4 0
CREATED

vop upsert docs k1 7 meta 14 str
1 0 0 0
{"cat":"news"}
STORED

vop upsert docs k2 7 meta 16 str
0 1 0 0
{"cat":"sports"}
STORED

vop search docs vector 7 2 withmeta str
1 0 0 0
VECTORS 2
k1 0 14
{"cat":"news"}
k2 1 16
{"cat":"sports"}
END

vop search docs vector 7 2 filter 10 str
1 0 0 0
cat = news
VECTORS 1
k1 0
END
```

## License

Apache License 2.0을 따릅니다. 자세한 내용은 [LICENSE](LICENSE)를 참고하세요.
