# Arcus Memcached - 벡터 명령어

## Creation 명령

### vop create

벡터 인덱스를 생성합니다.

```
vop create <index> <dim> <expiretime> [<maxcount>] [metric <m>] [quant <q>]
    [M <n>] [efc <c>] [efs <s>]\r\n
```

#### 매개변수(Parameters)

- `<index>` (필수) : 생성할 인덱스의 이름
- `<dim>` (필수) : 인덱스에 저장할 벡터의 차원 수
- `<expiretime>` (필수) : 만료 시간
- `<maxcount>` (선택) : 인덱스에 저장할 수 있는 벡터의 최대 개수
  - 기본값 : 50,000
  - 최대값 : 1,000,000
- `metric <m>` (선택) : 벡터 간 거리를 계산하는 척도
  - `cos` : 두 벡터의 **각도**로 유사도를 측정 (기본값)
  - `l2` : 두 점 사이의 **직선 거리**(유클리드 거리)
  - `ip` : 두 벡터의 **내적**
  - `hamming` : 두 이진 벡터에서 **서로 다른 비트의 개수** (`quant b1`에서만 지정 가능)
  - `tanimoto` : 두 이진 벡터의 **겹치는 정도** 비율 (`quant b1`에서만 지정 가능)
- `quant <q>` (선택) : 벡터 좌표를 저장할 때 사용하는 양자화 방식
  - `f32` : 32bit 부동소수점 (기본값)
  - `f16` : 16bit 부동소수점
  - `i8` : 8bit 정수
  - `b1` : 1bit 이진값 (`metric`을 `hamming`, `tanimoto`만 지정 가능)
- `M <n>` (선택) : HNSW 그래프에서 한 노드가 가지는 최대 연결 수
  - 기본값 : 16
  - 클수록 검색 정확도가 높아지고 메모리 사용량이 늘어남
- `efc <c>` (선택) : 벡터 추가 시 탐색할 후보 수
  - 기본값 : 128
  - 클수록 그래프 품질이 좋아지고 벡터 삽입 시간이 늘어남
- `efs <s>` (선택) : 검색 시 탐색할 후보 수
  - 기본값 : 64
  - 클수록 정확도가 높아지고 검색 지연이 늘어남

#### 응답(Response)

인덱스가 성공적으로 생성되면 `CREATED`를 반환합니다.

```
CREATED\r\n
```

단, **예외 및 오류 응답 메시지**는 다음과 같습니다.

| 응답 메시지 | 설명 |
|----|----|
| `EXISTS` | 같은 이름의 아이템이 이미 존재함 |
| `CLIENT_ERROR {reason}` | 사용자의 잘못된 요청. `{reason}`에 구체적인 원인이 포함됨 |
| `SERVER_ERROR {reason}` | 서버 내부 오류. `{reason}`에 구체적인 원인이 포함됨 |

## Storage 명령

### vop upsert

인덱스에 벡터를 저장합니다. 같은 벡터 이름이 이미 존재하면 새로운 값으로 변경합니다.

```
vop upsert <index> <vkey> <vector_bytes> [meta <metabytes>] [bin|str]\r\n
<vector_data>\r\n
[<metadata>\r\n]
```

#### 매개변수(Parameters)

- `<index>` (필수) : 벡터를 저장할 인덱스의 이름
- `<vkey>` (필수) : 벡터를 식별하는 고유한 이름
- `<vector_bytes>` (필수) : 벡터 데이터의 전체 크기
- `meta ...` (선택) : 벡터에 함께 저장할 속성 정보
  - `<metabytes>` (필수) : 벡터에 함께 저장할 속성 JSON 데이터 크기
  - `<metadata>` (필수) : 벡터에 함께 저장할 속성 JSON 데이터
- `bin|str` (선택) : 입력할 벡터 데이터의 형식
  - `bin` : 바이트 배열 형식의 벡터 데이터 (기본값)
  - `str` : 공백으로 구분된 문자열 형식의 벡터 데이터
- `<vector_data>` (필수) : 입력할 벡터 데이터

#### 응답(Response)

벡터가 성공적으로 저장되면 `STORED`를 반환합니다.

```
STORED\r\n
```

벡터가 성공적으로 변경되면 `REPLACED`를 반환합니다.

```
REPLACED\r\n
```

단, **예외 및 오류 응답 메시지**는 다음과 같습니다.

| 응답 메시지 | 설명 |
|----|----|
| `NOT_FOUND` | 대상 인덱스가 존재하지 않음 |
| `TYPE_MISMATCH` | 대상 키가 존재하지만 인덱스 타입이 아님 |
| `OVERFLOWED` | Maxcount를 초과하여 삽입 실패 |
| `CLIENT_ERROR {reason}` | 사용자의 잘못된 요청. `{reason}`에 구체적인 원인이 포함됨 |
| `SERVER_ERROR {reason}` | 서버 내부 오류. `{reason}`에 구체적인 원인이 포함됨 |

### vop setmeta

벡터의 속성을 새로운 값으로 변경합니다.

```
vop setmeta <index> <vkey> <metabytes>\r\n
<metadata>\r\n
```

#### 매개변수(Parameters)

- `<index>` (필수) : 대상 인덱스의 이름
- `<vkey>` (필수) : 대상 벡터의 이름
- `<metabytes>` (필수) : 속성 JSON 데이터 크기
- `<metadata>` (필수) : 속성 JSON 데이터

#### 응답(Response)

속성이 성공적으로 변경되면 `STORED`를 반환합니다.

```
STORED\r\n
```

단, **예외 및 오류 응답 메시지**는 다음과 같습니다.

| 응답 메시지 | 설명 |
|----|----|
| `NOT_FOUND` | 대상 인덱스가 존재하지 않음 |
| `NOT_FOUND_ELEMENT` | 대상 벡터 이름이 존재하지 않음 |
| `TYPE_MISMATCH` | 대상 키가 존재하지만 인덱스 타입이 아님 |
| `CLIENT_ERROR {reason}` | 사용자의 잘못된 요청. `{reason}`에 구체적인 원인이 포함됨 |
| `SERVER_ERROR {reason}` | 서버 내부 오류. `{reason}`에 구체적인 원인이 포함됨 |

## Retrieval 명령

### vop search (vkey)

인덱스에 이미 저장된 벡터 이름을 기준으로 가장 가까운 벡터를 조회합니다.

```
vop search <index> vkey <vkey> <num> [filter <filter_bytes>] [withmeta]\r\n
[<term> [and|or <term> ...]\r\n]
```

#### 매개변수(Parameters)

- `<index>` (필수) : 조회할 인덱스의 이름
- `vkey <vkey>` (필수) : 기준 대상 벡터의 이름
- `<num>` (필수) : 반환받을 벡터의 최대 개수
- `filter ...` (선택) : 속성 조건에 맞는 벡터만 반환
  - `<filter_bytes>` (필수) : 필터 문자열 크기
  - `<term>` (필수) : 단일 조건 (`<field>[ ]<op>[ ]<value>` 형식)
    - `<field>` : 조건에 사용할 속성 이름 (최상위 필드만 가능)
    - `<op>` : 조건 연산자
      - `=`, `!=` : 동등/부등 연산자 (숫자, 문자열, `true`, `false`, `null`)
      - `<`, `<=`, `>`, `>=` : 미만/이하/초과/이상 연산자 (숫자, 문자열)
    - `<value>` : 조건에 사용할 기준값. 공백이 포함된 값은 작은따옴표(`'`)나 큰따옴표(`"`)로 감싸야 함 (예: `'science fiction'`)
    - 조건 연산자 앞뒤의 공백은 넣거나 생략 가능
  - **다중 조건식**: 여러 조건을 `and` 또는 `or`로 연결
    - `and`와 `or`는 우선순위 없이 왼쪽부터 차례로 처리됨
- `withmeta` (선택) : 결과에 속성을 함께 반환

#### 응답(Response)

조회된 데이터는 `VECTORS` 블록으로 반환하며, 조회가 모두 완료되면 `END`를 반환합니다.

```
VECTORS <count>\r\n
<vkey> <score> [<metabytes>]\r\n
[<metadata>\r\n]
...
END\r\n
```

- `VECTORS ...`
  - 조회에 성공한 벡터의 개수(`<count>`)를 반환
  - `<count>`만큼 데이터 블록(`<vkey>`, `<score>`, `<metabytes>`, `<metadata>`) 반복 출력
    - `<score>` : 해당 벡터와 기준 벡터 사이의 거리. 값이 작을수록 유사하며, 계산 방식은 `metric`에 따라 다름
      - `cos` : [Cosine distance](https://en.wikipedia.org/wiki/Cosine_similarity#Cosine_distance) (`1 - cos`)
      - `l2` : [Squared Euclidean distance](https://en.wikipedia.org/wiki/Euclidean_distance#Squared_Euclidean_distance)
      - `ip` : `1 - 내적` ([Dot product](https://en.wikipedia.org/wiki/Dot_product))
      - `hamming` : [Hamming distance](https://en.wikipedia.org/wiki/Hamming_distance)
      - `tanimoto` : Jaccard distance (`1 - Tanimoto 유사도`, [Jaccard index](https://en.wikipedia.org/wiki/Jaccard_index))
    - `<metabytes>`, `<metadata>`는 `withmeta`가 주어진 경우에 한해 출력
- `END` : 데이터 반환의 종료를 의미

단, **예외 및 오류 응답 메시지**는 다음과 같습니다.

| 응답 메시지 | 설명 |
|----|----|
| `NOT_FOUND` | 대상 인덱스가 존재하지 않음 |
| `NOT_FOUND_ELEMENT` | 대상 벡터 이름이 존재하지 않음 |
| `TYPE_MISMATCH` | 대상 키가 존재하지만 인덱스 타입이 아님 |
| `CLIENT_ERROR {reason}` | 사용자의 잘못된 요청. `{reason}`에 구체적인 원인이 포함됨 |
| `SERVER_ERROR {reason}` | 서버 내부 오류. `{reason}`에 구체적인 원인이 포함됨 |

### vop search (vector)

주어진 벡터를 기준으로 가장 가까운 벡터를 조회합니다.

```
vop search <index> vector <vector_bytes> <num>
    [filter <filter_bytes>] [withmeta] [bin|str]\r\n
<vector_data>\r\n
[<term> [and|or <term> ...]\r\n]
```

#### 매개변수(Parameters)

- `<index>` (필수) : 조회할 인덱스의 이름
- `<vector_bytes>` (필수) : 대상 벡터 데이터의 전체 크기
- `<num>` (필수) : 반환받을 벡터의 최대 개수
- `filter ...` (선택) : 속성 조건에 맞는 벡터만 반환
  - `<filter_bytes>` (필수) : 필터 문자열 크기
  - `<term>` (필수) : 단일 조건 (`<field>[ ]<op>[ ]<value>` 형식)
    - `<field>` : 조건에 사용할 속성 이름 (최상위 필드만 가능)
    - `<op>` : 조건 연산자
      - `=`, `!=` : 동등/부등 연산자 (숫자, 문자열, `true`, `false`, `null`)
      - `<`, `<=`, `>`, `>=` : 미만/이하/초과/이상 연산자 (숫자, 문자열)
    - `<value>` : 조건에 사용할 기준값. 공백이 포함된 값은 작은따옴표(`'`)나 큰따옴표(`"`)로 감싸야 함 (예: `'science fiction'`)
    - 조건 연산자 앞뒤의 공백은 넣거나 생략 가능
  - **다중 조건식**: 여러 조건을 `and` 또는 `or`로 연결
    - `and`와 `or`는 우선순위 없이 왼쪽부터 차례로 처리됨
- `withmeta` (선택) : 결과에 속성을 함께 반환
- `bin|str` (선택) : 입력할 벡터 데이터의 형식
  - `bin` : 바이트 배열 형식의 벡터 데이터 (기본값)
  - `str` : 공백으로 구분된 문자열 형식의 벡터 데이터
- `<vector_data>` (필수) : 입력할 벡터 데이터

#### 응답(Response)

조회된 데이터는 `VECTORS` 블록으로 반환하며, 조회가 모두 완료되면 `END`를 반환합니다.

```
VECTORS <count>\r\n
<vkey> <score> [<metabytes>]\r\n
[<metadata>\r\n]
...
END\r\n
```

- `VECTORS ...`
  - 조회에 성공한 벡터의 개수(`<count>`)를 반환
  - `<count>`만큼 데이터 블록(`<vkey>`, `<score>`, `<metabytes>`, `<metadata>`) 반복 출력
    - `<score>` : 해당 벡터와 기준 벡터 사이의 거리. 값이 작을수록 유사하며, 계산 방식은 `metric`에 따라 다름
      - `cos` : [Cosine distance](https://en.wikipedia.org/wiki/Cosine_similarity#Cosine_distance) (`1 - cos`)
      - `l2` : [Squared Euclidean distance](https://en.wikipedia.org/wiki/Euclidean_distance#Squared_Euclidean_distance)
      - `ip` : `1 - 내적` ([Dot product](https://en.wikipedia.org/wiki/Dot_product))
      - `hamming` : [Hamming distance](https://en.wikipedia.org/wiki/Hamming_distance)
      - `tanimoto` : Jaccard distance (`1 - Tanimoto 유사도`, [Jaccard index](https://en.wikipedia.org/wiki/Jaccard_index))
    - `<metabytes>`, `<metadata>`는 `withmeta`가 주어진 경우에 한해 출력
- `END` : 데이터 반환의 종료를 의미

단, **예외 및 오류 응답 메시지**는 다음과 같습니다.

| 응답 메시지 | 설명 |
|----|----|
| `NOT_FOUND` | 대상 인덱스가 존재하지 않음 |
| `TYPE_MISMATCH` | 대상 키가 존재하지만 인덱스 타입이 아님 |
| `CLIENT_ERROR {reason}` | 사용자의 잘못된 요청. `{reason}`에 구체적인 원인이 포함됨 |
| `SERVER_ERROR {reason}` | 서버 내부 오류. `{reason}`에 구체적인 원인이 포함됨 |

### vop getmeta

벡터의 속성을 조회합니다.

```
vop getmeta <index> <vkey>\r\n
```

#### 매개변수(Parameters)

- `<index>` (필수) : 대상 인덱스의 이름
- `<vkey>` (필수) : 대상 벡터의 이름

#### 응답(Response)

조회된 속성 정보는 `META` 블록으로 반환됩니다.

```
META <vkey> <metabytes>\r\n
<metadata>\r\n
```

단, **예외 및 오류 응답 메시지**는 다음과 같습니다.

| 응답 메시지 | 설명 |
|----|----|
| `NOT_FOUND` | 대상 인덱스가 존재하지 않음 |
| `NOT_FOUND_ELEMENT` | 대상 벡터 이름이 존재하지 않음 |
| `TYPE_MISMATCH` | 대상 키가 존재하지만 인덱스 타입이 아님 |
| `CLIENT_ERROR {reason}` | 사용자의 잘못된 요청. `{reason}`에 구체적인 원인이 포함됨 |
| `SERVER_ERROR {reason}` | 서버 내부 오류. `{reason}`에 구체적인 원인이 포함됨 |

## Deletion 명령

### vop delete

인덱스에서 벡터 하나를 제거합니다.

```
vop delete <index> <vkey>\r\n
```

#### 매개변수(Parameters)

- `<index>` (필수) : 대상 인덱스의 이름
- `<vkey>` (필수) : 대상 벡터의 이름

#### 응답(Response)

벡터가 성공적으로 제거되면 `DELETED`를 반환합니다.

```
DELETED\r\n
```

단, **예외 및 오류 응답 메시지**는 다음과 같습니다.

| 응답 메시지 | 설명 |
|----|----|
| `NOT_FOUND` | 대상 인덱스가 존재하지 않음 |
| `NOT_FOUND_ELEMENT` | 대상 벡터 이름이 존재하지 않음 |
| `TYPE_MISMATCH` | 대상 키가 존재하지만 인덱스 타입이 아님 |
| `CLIENT_ERROR {reason}` | 사용자의 잘못된 요청. `{reason}`에 구체적인 원인이 포함됨 |
| `SERVER_ERROR {reason}` | 서버 내부 오류. `{reason}`에 구체적인 원인이 포함됨 |

### vop drop

인덱스를 제거합니다. (빈 인덱스가 아니어도 제거할 수 있습니다.)

```
vop drop <index>\r\n
```

#### 매개변수(Parameters)

- `<index>` (필수) : 대상 인덱스의 이름

#### 응답(Response)

인덱스가 성공적으로 제거되면 `DROPPED`를 반환합니다.

```
DROPPED\r\n
```

단, **예외 및 오류 응답 메시지**는 다음과 같습니다.

| 응답 메시지 | 설명 |
|----|----|
| `NOT_FOUND` | 대상 인덱스가 존재하지 않음 |
| `TYPE_MISMATCH` | 대상 키가 존재하지만 인덱스 타입이 아님 |
| `CLIENT_ERROR {reason}` | 사용자의 잘못된 요청. `{reason}`에 구체적인 원인이 포함됨 |
| `SERVER_ERROR {reason}` | 서버 내부 오류. `{reason}`에 구체적인 원인이 포함됨 |
